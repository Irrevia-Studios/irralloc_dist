#!/usr/bin/env python3
"""Offline experiments: test supported LTO/CFI combinations, not just flag lists."""
import json
import os
import pathlib
import shlex
import signal
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from process_policy import limit_core_dumps
from validation import require
from toolchain import configure_tools, command_tools
from hardening import TARGET, NORMALIZE, configure_rust, cxx_assertion_flags
from core_sysroot import rebuild
from full_lto import convert_archive, inspect_link, prepare_link

limit_core_dumps()
OUT = pathlib.Path(os.environ.get('PROBE_DIR', ROOT / 'builds/hardening-probes')).resolve()
OUT.mkdir(parents=True, exist_ok=True)
profiles = []
for name, lto, normalized in [
    ('full-normalized', 'off', True),
    ('deferred-normalized', 'off', True),
    ('fat-normalized', 'fat', True),
    ('deferred-native-integers', 'off', False),
]:
    env = os.environ.copy()
    flags = configure_rust(env, False)
    flags[flags.index('lto=off')] = 'lto=' + lto
    flags[flags.index('sanitizer-cfi-normalize-integers=yes')] = (
        'sanitizer-cfi-normalize-integers=' + ('yes' if normalized else 'no'))
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    env['RUSTFLAGS'] = shlex.join(flags)
    directory = OUT / name
    directory.mkdir(exist_ok=True)
    records = []

    def run(command, run_env=None):
        command = command_tools(command, env)
        start = time.monotonic()
        r = subprocess.run(command, cwd=ROOT, env=run_env or env,
                           capture_output=True, text=True, timeout=180)
        records.append(dict(command=command, returncode=r.returncode,
                            stdout=r.stdout, stderr=r.stderr,
                            seconds=time.monotonic() - start))
        if r.returncode:
            raise SystemExit(r.stdout + r.stderr)
        return r

    flags = rebuild(env, directory, run)
    archive = directory / 'cfi-edges.a'
    binary = directory / 'cfi-edges'
    run(['rustc', '--edition=2024', '--crate-type=staticlib', *flags,
         ROOT / 'tests/cfi_edges.rs', '-o', archive])
    if name == 'full-normalized':
        archive = convert_archive(archive, directory / 'full-lto', env)
    native = [NORMALIZE] if normalized else []
    link = prepare_link(binary)
    run([env.get('CC', 'clang'), '-O2', '-flto=full', *native,
         '-fcf-protection=full', '-fvisibility=hidden', '-fsanitize=cfi',
         '-fsanitize-trap=all', '-fuse-ld=lld', ROOT / 'tests/cfi_edges.c',
         archive, '-Wl,--save-temps', '-o', binary])
    lto_evidence = inspect_link(binary, env, ('main', 'rust_callback'), link=link) if name == 'full-normalized' else None
    outcomes = {}
    for mode in ['native-good', 'rust-good', 'native-bad', 'rust-bad']:
        r = subprocess.run([str(binary), mode], env=env,
                           capture_output=True, text=True, timeout=30)
        outcomes[mode] = dict(returncode=r.returncode, stdout=r.stdout, stderr=r.stderr)
    valid = all(outcomes[mode]['returncode'] == 0 for mode in ['native-good', 'rust-good'])
    traps = all(outcomes[mode]['returncode'] == -signal.SIGILL for mode in ['native-bad', 'rust-bad'])
    profiles.append(dict(name=name, rust_flags=flags, native_normalization=normalized, full_lto=lto_evidence,
                         valid_callbacks_succeed=valid, incompatible_callbacks_trap=traps,
                         compatible=valid and traps, outcomes=outcomes, commands=records))
    (OUT / 'hardening-probes.json').write_text(
        json.dumps(dict(target=TARGET, profiles=profiles), indent=2) + '\n')
    print(name, 'compatible=' + str(valid and traps),
          {mode: item['returncode'] for mode, item in outcomes.items()}, flush=True)

require(profiles[0]['compatible'], 'The production profile must preserve valid callbacks and reject invalid ones')

# CFI-icall applies to a call through a function pointer even when the wrapper
# has default ELF or public LTO type visibility. Verify both across a real DSO/application boundary
# before treating visibility as a replacement for the narrow handler exemption.
handler_env = os.environ.copy()
configure_tools(handler_env)
handler_commands = []
cpp = handler_env.get('CXX', 'clang++')
native_warnings = ['-Weverything', '-Werror', '-Wno-c++98-compat',
                   '-Wno-c++98-compat-pedantic']
handler_library = OUT / 'cfi-handler.so'
handler_client = OUT / 'cfi-handler-client'
for command in [
    [cpp, '-std=c++17', '-O2', '-flto=full', '-fPIC', '-fvisibility=hidden',
     *cxx_assertion_flags(handler_env),
     '-fsanitize=cfi', '-fsanitize-trap=all', '-fuse-ld=lld', *native_warnings,
     '-shared', ROOT / 'tests/cfi_handler.cpp', '-o', handler_library],
    [cpp, '-std=c++17', '-O2', *native_warnings,
     *cxx_assertion_flags(handler_env),
     ROOT / 'tests/cfi_handler_client.cpp', handler_library,
     '-Wl,-rpath,' + str(OUT), '-o', handler_client],
]:
    command = command_tools(command, handler_env)
    result = subprocess.run(command, cwd=ROOT, env=handler_env,
                            capture_output=True, text=True, timeout=180)
    handler_commands.append(dict(command=command, returncode=result.returncode,
                                 stdout=result.stdout, stderr=result.stderr))
    require(result.returncode == 0, result.stdout + result.stderr)
handler_outcomes = {}
for mode in ['local', 'default', 'lto_public', 'external']:
    child = {key: value for key, value in handler_env.items()
             if not key.startswith('FIXTURE_HANDLER_')}
    if mode != 'local':
        child['FIXTURE_HANDLER_' + mode.upper()] = '1'
    result = subprocess.run([str(handler_client)], env=child,
                            capture_output=True, text=True, timeout=30)
    handler_outcomes[mode] = dict(returncode=result.returncode,
                                 stdout=result.stdout, stderr=result.stderr)
    require(result.returncode == (-signal.SIGILL if mode in ('default', 'lto_public') else 0), mode)
for define, diagnostic in [(None, 'only applies to'),
                           ('TEST_FUNCTION', 'only applies to'),
                           ('TEST_ELF_PUBLIC', 'attribute argument not supported: public')]:
    # Compiler wrappers can add linker-only flags; ignore those only for this
    # syntax-only rejection probe so the attribute diagnostic remains visible.
    command = [cpp, '-std=c++17', '-fsyntax-only', *native_warnings,
               '-Wno-unused-command-line-argument',
               ROOT / 'tests/cfi_handler_invalid.cpp']
    if define:
        command += ['-D' + define + '=1']
    command = command_tools(command, handler_env)
    result = subprocess.run(command, cwd=ROOT, env=handler_env,
                            capture_output=True, text=True, timeout=30)
    handler_commands.append(dict(command=command, returncode=result.returncode,
                                 stdout=result.stdout, stderr=result.stderr))
    require(result.returncode != 0 and diagnostic in result.stderr, result.stderr)
(OUT / 'handler-cfi-probes.json').write_text(json.dumps(dict(
    commands=handler_commands, outcomes=handler_outcomes,
    default_elf_visibility_exempts_icall=False,
    public_lto_visibility_exempts_icall=False,
    public_lto_attribute_applies_to_function_pointer_api=False,
    elf_visibility_public_spelling_supported=False), indent=2) + '\n')
print('Handler CFI: default ELF and public LTO wrappers trap external callbacks; narrow exemption passes')
print('Completed LTO/CFI experiments; see ' + str(OUT / 'hardening-probes.json'))
