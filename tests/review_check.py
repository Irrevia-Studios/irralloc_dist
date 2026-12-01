#!/usr/bin/env python3
"""Focused offline checks for fork, shared policy, mapping and size queries."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shlex
import signal
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from validation import require
from elf_layout import read_layout, fixture_defines
from toolchain import configure_tools, command_tools
from hardening import TARGET, configure_rust, configuration_environment  # noqa: E402
from process_policy import decoded_output, limit_core_dumps
from validation import completed_configuration

parser = argparse.ArgumentParser()
parser.add_argument('--build-dir', required=True)
args = parser.parse_args()
OUT = Path(args.build_dir).resolve()
configuration = completed_configuration(OUT)
LIB = OUT / 'libirralloc.so'
FIX = OUT / 'review-fixtures'
FIX.mkdir(exist_ok=True)
REPORT = OUT / 'review-results.json'
PROGRESS = OUT / 'review-progress.json'
REPORT.unlink(missing_ok=True)
env = os.environ.copy()
env = configuration_environment(env, configuration)
env['CARGO_NET_OFFLINE'] = 'true'
env['IRRALLOC_RUST_INVOCATION_LOG'] = str(OUT / 'rust-invocations.jsonl')
configure_rust(env, configuration.get('CONFIG_NATIVE', 'true') == 'true')
flags = json.loads((OUT / 'hardening.json').read_text())['rust_flags']
env['RUSTFLAGS'] = shlex.join(flags)
env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
limit_core_dumps()
checks = []
binary_hash = hashlib.sha256(LIB.read_bytes()).hexdigest()


def save(destination, complete):
    temporary = destination.with_suffix('.json.tmp')
    temporary.write_text(json.dumps(dict(configuration=configuration, binary_sha256=binary_hash,
                                        complete=complete, checks=checks), indent=2) + '\n')
    temporary.replace(destination)


def run(command, label, expected=0, diagnostic=None, extra=None):
    child_env = env.copy()
    child_env.update(extra or {})
    start = time.monotonic()
    command = command_tools(command, child_env)
    try:
        result = subprocess.run(command, cwd=ROOT, env=child_env, text=True,
                                capture_output=True, timeout=90)
        code, stdout, stderr = result.returncode, result.stdout, result.stderr
        passed = code == expected and (diagnostic is None or diagnostic in stderr)
    except subprocess.TimeoutExpired as error:
        code, stdout, stderr, passed = None, decoded_output(error.stdout), decoded_output(error.stderr), False
    checks.append(dict(label=label, command=command, expected=expected,
                       returncode=code, passed=passed, stdout=stdout, stderr=stderr,
                       seconds=time.monotonic() - start, extra_environment=extra or {}))
    save(PROGRESS, False)
    print(('PASS ' if passed else 'FAIL ') + label, flush=True)
    if not passed:
        raise SystemExit(f'{label}: expected {expected}, got {code}\n{stderr}')
    return stdout


canary = 8 if configuration.get('CONFIG_SLAB_CANARY', 'true') == 'true' else 0
isolated_working = (int(configuration.get('CONFIG_ISOLATED_TYPES_MAX', 16)) > 0
                    and int(configuration.get('CONFIG_ISOLATED_VA_BUDGET', 67108864)) >= 67108864)
maximum = 131072 if configuration.get('CONFIG_EXTENDED_SIZE_CLASSES', 'true') == 'true' else 16384
slots = int(configuration.get('CONFIG_GUARDED_SLOTS', 128))
cc = env.get('CC', 'clang')
private = OUT / 'libirralloc.test.so' if configuration.get('CONFIG_RUST_UB_CHECKS', 'false') == 'false' else LIB
layout = read_layout(private, env)


def compile_fixture(name, shared=False):
    output = FIX / (name + ('.so' if shared else ''))
    command = [cc, '-std=c17', '-O2', '-fno-builtin', '-Wall', '-Wextra', '-Werror',
               '-I', ROOT / 'include', f'-DTEST_CANARY={canary}',
               f'-DTEST_MAX_SMALL={maximum}', f'-DTEST_TRUSTED_CANARY_SAMPLE_RATE={configuration.get("CONFIG_TRUSTED_CANARY_SAMPLE_RATE",10000)}', f'-DTEST_GUARDED_SLOTS={slots}', *fixture_defines(layout)]
    if shared:
        command += ['-shared', '-fPIC']
    command += [ROOT / 'tests' / (name + '.c')]
    if not shared:
        command += [LIB, '-Wl,-rpath,' + str(OUT), '-lpthread', '-ldl']
    command += ['-o', output]
    run(command, 'compile ' + name)
    return output


startup = compile_fixture('startup_query')
run([startup], 'foreign fast-size sentinel before constructors and main initialization')
bootstrap_shim = compile_fixture('bootstrap_shim', shared=True)
bootstrap = compile_fixture('bootstrap_fork')
for phase in ['policy-writer', 'cold-seed', 'cold-map', 'registered']:
    run([bootstrap], 'fork during ' + phase,
        extra={'LD_PRELOAD': str(bootstrap_shim), 'FIXTURE_BOOTSTRAP_PHASE': phase})
private = OUT / 'libirralloc.test.so' if configuration.get('CONFIG_RUST_UB_CHECKS', 'false') == 'false' else LIB
symbols = run(['llvm-nm', '--defined-only', private], 'locate private policy descriptor')
offsets = [line.split()[0] for line in symbols.splitlines()
           if line.split() and line.split()[-1] == 'irralloc_type_policy_page']

require(len(offsets) == 1, 'Validation failed: len(offsets) == 1')
policy = compile_fixture('fork_policy')
for mask in range(4):
    run([policy, mask], f'late parent selection {mask}: child and grandchild')
for mode in ['readonly', 'descriptor', 'capabilities', 'pid-collision']:
    run([policy, mode, offsets[0]], 'child policy ' + mode)
if canary and isolated_working:
    states = compile_fixture('canary_states')
    run([states], 'per-slot active and inactive canaries preserve held references')
    run([states, 'trusted'], 'complete access claims retain active/inactive canary writes')
    if (configuration.get('CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH', '1') == '0' and
            configuration.get('CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH', '1') == '0'):
        run([states, 'corrupt'], 'reject replayed active canary in an inactive slot',
            expected=-signal.SIGABRT, diagnostic='inactive canary corrupted')
        run([states, 'trusted-corrupt'], 'complete access claims retain inactive validation',
            expected=-signal.SIGABRT, diagnostic='inactive canary corrupted')
if (canary and int(configuration.get('CONFIG_GUARDED_SAMPLE_RATE', 10000)) == 0
        and configuration.get('CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH', '1') == '0'
        and configuration.get('CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH', '1') == '0'):
    reuse = compile_fixture('canary_reuse')
    for placement in ['shared', 'private'] if isolated_working else ['shared']:
        for claims in ['ordinary', 'trusted']:
            run([reuse, placement, claims], 'fresh allocation canaries preserve ' + placement + ' ' + claims + ' lifecycle and fork')
if int(configuration.get('CONFIG_GUARDED_SAMPLE_RATE', 10000)) == 0:
    adjacent = compile_fixture('adjacent_canaries')
    adjacent_rate = int(configuration.get('CONFIG_ADJACENT_CANARY_SAMPLE_RATE', 10000))
    adjacent_always = configuration.get('CONFIG_ADJACENT_CANARY_ALWAYS', 'false') == 'true'
    every_release = adjacent_always or adjacent_rate == 1
    quarantined = any(int(configuration.get(key, 1)) != 0 for key in (
        'CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH', 'CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH'))
    for placement in ['', 'private-'] if isolated_working else ['']:
        for mode in ['valid', 'cleared', 'privileged']:
            run([adjacent, placement + mode], 'adjacent canaries preserve ' + placement + mode)
        if canary:
            run([adjacent, 'trusted-' + placement + 'valid'],
                'complete access claims preserve adjacent validation ' + placement)
            for mode in ['left', 'right']:
                if every_release:
                    run([adjacent, 'trusted-' + placement + mode],
                        'complete access claims retain adjacent canary ' + placement + mode,
                        expected=-signal.SIGABRT, diagnostic='adjacent slot canary corrupted')
                run([adjacent, 'trusted-' + placement + 'privileged-' + mode],
                    'privileged forces trusted adjacent canary ' + placement + mode,
                    expected=-signal.SIGABRT, diagnostic='adjacent slot canary corrupted')
            if every_release and quarantined:
                run([adjacent, 'trusted-' + placement + 'quarantined'],
                    'complete access claims retain adjacent inactive canary ' + placement,
                    expected=-signal.SIGABRT, diagnostic='adjacent slot canary corrupted')
            modes = ['left', 'right', 'retained', 'final', 'moving']
            if every_release:
                for mode in modes + (['quarantined'] if quarantined else []):
                    run([adjacent, placement + mode], 'reject adjacent canary ' + placement + mode,
                        expected=-signal.SIGABRT, diagnostic='adjacent slot canary corrupted')
            elif adjacent_rate == 0:
                for mode in ['skip-left', 'skip-right']:
                    run([adjacent, placement + mode], 'disabled ordinary adjacency ' + placement + mode)
            for mode in modes:
                run([adjacent, placement + 'privileged-' + mode],
                    'privileged forces adjacent canary ' + placement + mode,
                    expected=-signal.SIGABRT, diagnostic='adjacent slot canary corrupted')
            if not quarantined:
                run([adjacent, placement + 'unused'], 'unused neighbor skipped ' + placement)
if (configuration.get('CONFIG_WRITE_AFTER_FREE_CHECK','true')=='true' and
        configuration.get('CONFIG_GUARDED_SAMPLE_RATE','10000')=='0' and
        configuration.get('CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH','1')=='0' and
        configuration.get('CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH','1')=='0'):
    reuse = compile_fixture('trusted_reuse')
    for mask in range(8):
        run([reuse,'zero',mask],f'access claims {mask} retain zero-on-free')
        run([reuse,'lottery',mask],f'access claims {mask} retain WAF detection',
            expected=-signal.SIGABRT,diagnostic='detected write after free')
    run([reuse,'opt-out',7],'privileged opt-out restores full WAF scanning',
        expected=-signal.SIGABRT,diagnostic='detected write after free')
shim = compile_fixture('fault_shim', shared=True)
faults = compile_fixture('faults')
fault_env = {'LD_PRELOAD': str(shim)}
for mode in ['hint-enomem', 'hint-einval', 'hint-ignored', 'map', 'map-large',
             'map-eagain', 'map-large-eagain', 'commit-partial',
             'fixed-failure', 'fixed-privileged', 'fixed-eagain', 'hole', 'growth-partial']:
    run([faults, mode], 'mapping ' + mode, extra=fault_env)
run([faults, 'growth-partial-fatal'], 'failed growth protection rollback fails closed',
    expected=-signal.SIGABRT, diagnostic='failed to establish required memory protection', extra=fault_env)
if int(configuration.get('CONFIG_GUARDED_SAMPLE_RATE', 10000)) == 1 and slots >= 128:
    sampling = compile_fixture('sampling')
    run([sampling], 'forced-sampling capacities, saturation and fallback')
    for mode in ['left', 'right', 'uaf']:
        run([sampling, mode], 'sampled ' + mode, expected=-signal.SIGSEGV)
    for mode in ['wrong', 'strict', 'sized'] + (['canary'] if canary else []):
        run([sampling, mode], 'sampled ' + mode, expected=-signal.SIGABRT,
            diagnostic='fatal allocator error:')
    for mode in ['protect', 'purge']:
        run([sampling, mode], 'sampled ' + mode + ' failure', expected=-signal.SIGABRT,
            diagnostic='fatal allocator error:', extra=fault_env)
run(['cargo', 'rustc', '--release', '--frozen', '--target', TARGET,
     '--target-dir', OUT / 'rust', '--', '-D', 'warnings'], 'owned Rust compiler warnings')
run(['cargo', 'clippy', '--no-deps', '--release', '--frozen', '--target', TARGET,
     '--target-dir', OUT / 'rust', '--', '-W', 'clippy::all', '-W', 'clippy::pedantic',
     '-W', 'clippy::nursery', '-W', 'clippy::cargo', '-W', 'clippy::restriction',
     '-D', 'warnings'], 'owned Rust strict Clippy audit')
save(REPORT, True)
published = json.loads(REPORT.read_text())
require(published['complete'] and published['checks'] == checks, "Validation failed: published['complete'] and published['checks'] == checks")
print(f'{len(checks)} focused checks passed; {REPORT}')
