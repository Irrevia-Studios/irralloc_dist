#!/usr/bin/env python3
"""Offline lifecycle, strict reference policy and protection regressions."""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from process_policy import limit_core_dumps
from validation import require
from toolchain import configure_tools, command_tools
from hardening import host_rust_flags, cxx_assertion_flags, configuration_environment

parser = argparse.ArgumentParser()
parser.add_argument('--build-dir', required=True)
args = parser.parse_args()
OUT = Path(args.build_dir).resolve()

require((OUT / 'build-complete.json').is_file(), "Validation failed: (OUT / 'build-complete.json').is_file()")
config = json.loads((OUT / 'configuration.json').read_text())
env = os.environ.copy()
env = configuration_environment(env, config)
HOST_RUST_FLAGS = host_rust_flags(env)
env['CARGO_NET_OFFLINE'] = 'true'
env.setdefault('RUSTC_BOOTSTRAP', '1')
limit_core_dumps()
FIX = OUT / 'reference-fixtures'
FIX.mkdir(exist_ok=True)
checks = []

def run(command, label, expected=0, extra=None, diagnostic=None):
    child_env = env.copy()
    child_env.update(extra or {})
    command = command_tools(command, env)
    result = subprocess.run(command, cwd=ROOT, env=child_env,
                            text=True, capture_output=True, timeout=90)
    passed = result.returncode == expected and (diagnostic is None or diagnostic in result.stderr)
    checks.append(dict(label=label, command=command, expected=expected,
                       diagnostic=diagnostic, environment=extra or {},
                       passed=passed, returncode=result.returncode,
                       stdout=result.stdout, stderr=result.stderr))
    (OUT / 'reference-results.json').write_text(json.dumps(dict(configuration=config, checks=checks), indent=2) + '\n')
    print(('PASS ' if passed else 'FAIL ') + label, flush=True)
    if not passed:
        raise SystemExit(result.stdout + result.stderr + '\nUnexpected return code: ' + str(result.returncode))

maximum = 131072 if config.get('CONFIG_EXTENDED_SIZE_CLASSES', 'true') == 'true' else 16384
canary = 8 if config.get('CONFIG_SLAB_CANARY', 'true') == 'true' else 0
minimum = int(config.get('CONFIG_SLAB_QUARANTINE_MIN_LENGTH', 16)) if int(config.get('CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH', 1)) else 0
cc = env.get('CC', 'clang')
lib = OUT / 'libirralloc.so'
if config.get('CONFIG_CXX_ALLOCATOR', 'true') == 'true':
    aligned = FIX / 'aligned-delete'
    run([env.get('CXX', 'clang++'), '-std=c++17', '-fsized-deallocation', '-O2',
         *cxx_assertion_flags(env),
         '-fno-builtin', '-Wall', '-Wextra', '-Werror', '-I', ROOT / 'include',
         ROOT / 'tests/aligned_delete.cpp', lib, '-Wl,-rpath,' + str(OUT), '-o', aligned],
        'compile aligned delete validation')
    if config.get('CONFIG_ENFORCE_METADATA', 'false') != 'true':
        for n in (37, 300001):
            run([aligned, 'valid', n], f'aligned delete valid {n}')
            for mode in ('unsized', 'array', 'sized', 'nothrow', 'nothrow-array', 'zero'):
                run([aligned, mode, n], f'aligned delete rejects {mode} {n}',
                    -signal.SIGABRT, diagnostic='deallocation')
for name, shared in [('refcounts', False), ('protection_shim', True), ('protection', False)]:
    target = FIX / (name + ('.so' if shared else ''))
    command = [cc, '-std=c17', '-O2', '-fno-builtin', '-Wall', '-Wextra', '-Werror',
               '-I', ROOT / 'include', f'-DTEST_MAX_SMALL={maximum}',
               f'-DTEST_CANARY={canary}', f'-DTEST_MIN_DELAY={minimum}', ROOT / 'tests' / (name + '.c')]
    command += ['-shared', '-fPIC'] if shared else [lib, '-Wl,-rpath,' + str(OUT), '-lpthread', '-ldl']
    run(command + ['-o', target], 'compile ' + name)

shim = {'LD_PRELOAD': str(FIX / 'protection_shim.so')}
if config.get('CONFIG_ENFORCE_METADATA', 'false') == 'true':
    run([FIX / 'protection', 'fallback'], 'enforced key allocation failure',
        -signal.SIGABRT, shim, 'requested metadata sealing unavailable')
    run([FIX / 'protection', 'fallback'], 'enforced pkey protection failure',
        -signal.SIGABRT, {**shim, 'FIXTURE_PROTECTION': 'key-present'}, 'metadata protection failure')
else:
    if int(config.get('CONFIG_TYPE_METADATA_REGION_SIZE', 34359738368)) == 4096:
        run([FIX / 'refcounts', 'exhaustion'], 'bounded reference metadata exhaustion', -signal.SIGABRT, diagnostic='reference metadata exhausted')
    else:
        for mask in range(8):
            run([FIX / 'refcounts', 'positive', mask], 'reference lifecycle policy ' + str(mask))
        for mode in ('moves', 'failure', 'threads', 'concurrent-fork', 'delay', 'manual', 'compatible'):
            run([FIX / 'refcounts', mode], 'reference ' + mode)
        if int(config.get('CONFIG_ISOLATED_TYPES_MAX', 16)) and int(config.get('CONFIG_ISOLATED_VA_BUDGET', 67108864)) >= 67108864:
            for mask in (0, 7):
                run([FIX / 'refcounts', 'isolated', mask], 'isolated references policy ' + str(mask))
        for mode in ('retired-free', 'retired-realloc', 'released-dec', 'released-inc', 'wrong-inc', 'wrong-dec', 'released-query-usable', 'released-query-describe', 'released-query-canonical'):
            for n in (0, 500, maximum - canary, 300001):
                # Unregistered large pointers are unmanaged and silently ignored.
                if n == 300001 and mode in ('released-dec', 'released-inc'):
                    run([FIX / 'refcounts', mode, 0, n], f'unmanaged large {mode}', 99)
                    continue
                run([FIX / 'refcounts', mode, 0, n], f'reference rejection {mode} {n}', -signal.SIGABRT, diagnostic='fatal allocator error:')
        for n in (0, 500, maximum - canary, 300001):
            run([FIX / 'refcounts', 'underflow', 0, n], f'reference underflow retained {n}',
                -signal.SIGABRT if config.get('CONFIG_WARNINGS_ARE_ERRORS') == 'true' else 99,
                diagnostic='potential memory leak')
        for n in (500, maximum - canary, 300001):
            run([FIX / 'refcounts', 'interior', 0, n], f'interior reference accepted {n}', 99)
        for n in (0, 500, maximum - canary):
            run([FIX / 'refcounts', 'released-query-object', 0, n], f'released object query {n}', -signal.SIGABRT, diagnostic='fatal allocator error:')
        for mask in range(1, 8):
            for mode in ('strict-inc', 'strict-dec', 'unknown-inc', 'unknown-dec'):
                run([FIX / 'refcounts', mode, mask, 500], f'derived strict reference {mode} {mask}', -signal.SIGABRT, diagnostic='type mismatch')
        for mask in (1, 2, 4, 7):
            for mode in ('late-inc', 'late-dec'):
                run([FIX / 'refcounts', mode, mask], f'late reference policy {mode} {mask}', diagnostic='type mismatch')
    if config.get('CONFIG_SEAL_METADATA', 'true') == 'true':
        for mode in ('unavailable', 'key-present', 'guard-denied'):
            run([FIX / 'protection', 'fallback'], 'opportunistic protection ' + mode, extra={**shim, 'FIXTURE_PROTECTION': mode})
        key_present = {**shim, 'FIXTURE_PROTECTION': 'key-present'}
        run([FIX / 'protection', 'metadata-enomem'], 'recoverable fallback ENOMEM', extra=key_present)
        run([FIX / 'protection', 'metadata-eperm'], 'fatal fallback permission error', -signal.SIGABRT, key_present, 'non-ENOMEM mprotect failure')
    for mode in ('resize-free', 'resize-realloc'):
        run([FIX / 'protection', mode], 'moving resize rejects ' + mode, -signal.SIGABRT, shim, 'allocation is being resized')
    run([FIX / 'protection', 'resize-query'], 'moving resize read-only query', extra=shim)
    run([FIX / 'protection', 'resize-enomem'], 'moving resize failure retains count and owner', extra=shim)

if int(config.get('CONFIG_GUARD_SLABS_INTERVAL', 1)) == 4 and all(int(config.get(key, 1)) == 0 for key in (
        'CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH', 'CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH',
        'CONFIG_FREE_SLABS_MIN_REUSE_DELAY', 'CONFIG_FREE_SLABS_QUARANTINE_RANDOM_LENGTH',
        'CONFIG_GUARDED_SAMPLE_RATE')):
    layout = FIX / 'slab-layout'
    run([cc, '-std=c17', '-O2', '-fno-builtin', '-Wall', '-Wextra', '-Werror',
         '-I', ROOT / 'include', ROOT / 'tests/slab_layout.c', lib,
         '-Wl,-rpath,' + str(OUT), '-o', layout], 'compile slab selection fixture')
    for mode in ('guards', 'partial', 'cached', 'protected'):
        run([layout, mode], 'randomized slab ' + mode)

if (all(int(config.get(key, 1)) == 0 for key in (
        'CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH', 'CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH'))
        and int(config.get('CONFIG_FREE_SLABS_MIN_REUSE_DELAY', 16)) == 16
        and int(config.get('CONFIG_SLAB_SELECTION_WINDOW', 8)) == 8
        and int(config.get('CONFIG_ISOLATED_TYPES_MAX', 16)) > 0
        and int(config.get('CONFIG_ISOLATED_VA_BUDGET', 67108864)) >= 67108864):
    delayed = FIX / 'slab-reuse-delay'
    expect_zero = (config.get('CONFIG_ZERO_ON_FREE', 'true') == 'true' or
                   config.get('CONFIG_ZERO_ON_ALLOC', 'false') == 'true')
    run([cc, '-std=c17', '-O2', '-fno-builtin', '-Wall', '-Wextra', '-Werror',
         '-DTEST_EXPECT_ZERO=' + str(int(expect_zero)),
         '-I', ROOT / 'include', ROOT / 'tests/slab_reuse_delay.c', lib,
         '-Wl,-rpath,' + str(OUT), '-o', delayed], 'compile delayed cached-slab reuse regression')
    run([delayed], 'delayed cached-slab reuse preserves age and bounded growth')

state = FIX / 'reference-state'
run(['rustc', '--edition=2024', *HOST_RUST_FLAGS, ROOT / 'tests/reference_state.rs', '-o', state], 'compile reference state boundaries')
run([state], 'reference state transitions and fork gate reset')
run([state, 'underflow'], 'reference state underflow warns and retains', diagnostic='potential memory leak')
for mode in ('overflow', 'double-owner', 'busy-owner', 'finish-idle', 'retired-zero'):
    run([state, mode], 'reference state rejects ' + mode, -signal.SIGABRT)
print(str(len(checks)) + ' reference/protection checks passed')
