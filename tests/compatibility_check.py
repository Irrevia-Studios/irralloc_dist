#!/usr/bin/env python3
"""Native compiler-facing compatibility, scope and irreversible-policy contracts."""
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
from validation import completed_build
from toolchain import configure_tools, command_tools
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--build-dir', required=True)
args = parser.parse_args()
out = Path(args.build_dir).resolve()

config, _, marker = completed_build(out)
env = {k: v for k, v in os.environ.items() if not k.startswith('CONFIG_')}
env.update(config)
configure_tools(env)
env.setdefault("RUSTC_BOOTSTRAP", "1")
from hardening import host_rust_flags
limit_core_dumps()
binary = out / 'compatibility-fixture'
checks = []

def run(command, label, expected=0, diagnostic=None, absent=None):
    command = command_tools(command, env)
    result = subprocess.run(command, cwd=ROOT, env=env, text=True,
                            capture_output=True, timeout=120)
    wanted = (expected,) if isinstance(expected, int) else expected
    passed = (result.returncode in wanted and
              (diagnostic is None or diagnostic in result.stderr) and
              (absent is None or absent not in result.stderr))
    checks.append(dict(command=command, label=label, returncode=result.returncode,
                       passed=passed, expected=wanted, diagnostic=diagnostic,
                       absent=absent, stdout=result.stdout, stderr=result.stderr))
    (out / 'compatibility-results.json').write_text(json.dumps(
        dict(configuration=config, binary_sha256=marker['binary_sha256'], checks=checks), indent=2) + '\n')
    print(('PASS ' if passed else 'FAIL ') + label, flush=True)
    if not passed:
        raise SystemExit(result.stdout + result.stderr + '\nexit=' + str(result.returncode))

# C17 allocation conversions, compiler ABI names, and explicitly bounded raw
# buffers are intentional; pre-C11 source compatibility is outside this fixture.
run([env.get('CC', 'clang'), '-std=c17', '-D_GNU_SOURCE', '-O2', '-fno-builtin',
     '-Weverything', '-Werror', '-Wno-declaration-after-statement',
     '-Wno-unsafe-buffer-usage', '-Wno-reserved-identifier', '-Wno-pre-c11-compat',
     '-Wno-implicit-void-ptr-cast', '-I', ROOT / 'include',
     ROOT / 'tests/compatibility.c', out / 'libirralloc.so',
     '-Wl,-rpath,' + str(out), '-lpthread', '-o', binary], 'compile compatibility fixture')
if config.get('CONFIG_ENFORCE_METADATA') == 'true':
    print('Enforced-MPK capability/startup is covered by the required verifier; compatibility fixture compiled.')
    raise SystemExit(0)
fatal = -signal.SIGABRT
strict_warnings = config.get('CONFIG_WARNINGS_ARE_ERRORS', 'false') == 'true'
tolerant = (config.get('CONFIG_TOLERATE_REFCOUNT_TYPE_MISMATCH', 'false') == 'true'
            and not strict_warnings)
run([binary, 'foreign'], 'foreign references/allowances ignore even unreadable descriptors', absent='[irralloc]')
for n in [5000, 8500, 13000]:
    for mode in ['large-padding', 'large-padding-typed']:
        run([binary, mode, n], f'{mode} {n} excludes mapping padding and reclaims',
            -signal.SIGSEGV, 'logical-extent-final-release')
for mode in ['shrink-interior', 'shrink-interior-typed']:
    run([binary, mode], mode + ' balances retained-tail references and reclaims',
        -signal.SIGSEGV, 'retained-tail-final-release')
run([binary, 'shrink-allowance'], 'retained-tail allowance survives permanent mapping retirement')
for mode in ['compiler-shrink', 'compiler-shrink-held']:
    run([binary, mode], mode + ' updates live and inactive permanent allowance extents')
for n in [500, 16376, 300001]:
    for mode in ['interior', 'gc', 'unsafe', 'unsafe-revoked', 'unsafe-realloc', 'zero-retired']:
        run([binary, mode, n], f'{mode} {n}', absent='[irralloc]' if mode == 'gc' else None)
    run([binary, 'compiler-late', n], f'first API use preserves preexisting manual ownership {n}',
        fatal if strict_warnings else 0, 'potential memory leak')
    run([binary, 'unsafe-underflow', n], f'unsafe revoke underflow {n}', fatal,
        'unsafe allowance revoke underflow')
    run([binary, 'zero-write', n], f'destructive retirement detects/faults writes {n}',
        (fatal, -signal.SIGSEGV))
    run([binary, 'underflow', n], f'reference underflow {n}', fatal if strict_warnings else 0,
        'potential memory leak')
for mode in ['alias', 'alias-both']:
    run([binary, mode], mode)
for mode in ['alias-reverse', 'alias-transitive']:
    run([binary, mode], mode, 0 if tolerant else fatal, 'possible strict-aliasing violation')
for mode in ['mismatch', 'interior-mismatch', 'quiet-interior']:
    for n in [500, 300001]:
        suppressed = mode == 'quiet-interior' and tolerant
        diagnostic = None if suppressed else ('possible strict-aliasing violation' if mode == 'mismatch'
                                               else 'interior reference type does not match containing allocation type')
        run([binary, mode, n], f'{mode} {n}', 0 if tolerant else fatal,
            diagnostic, '[irralloc]' if suppressed else None)
slots = int(config.get('CONFIG_GUARDED_SLOTS', 128))
for mode in ['privileged', 'privileged-opt-out']:
    run([binary, mode, slots], mode)
run([binary, 'privileged-status-fork'], 'privileged status polls across fork')
for mode in ['unsafe-repeat', 'permanent-active', 'permanent-revoked']:
    run([binary, mode], mode)
run([binary, 'permanent-underflow'], 'permanently mapped revoke underflow', fatal,
    'unsafe allowance revoke underflow')
if config.get('CONFIG_ZERO_ON_ALLOC', 'false') == 'true':
    run([binary, 'reuse-zero'], 'dirty slab reuse is zeroed without zero-on-free')
if int(config.get('CONFIG_CLASS_REGION_SIZE', 34359738368)) <= 67108864:
    run([binary, 'exhaustion'], 'privileged exhaustion returns ENOMEM/capacity instead of abort')
policy = out / 'runtime-policy'
run(['rustc', '--edition=2024', *host_rust_flags(env), ROOT / 'tests/runtime_policy.rs',
     '-o', policy], 'compile conservative restart policy regression')
run([policy, 'zero-origin'], 'restart windows start at monotonic second zero and survive repeated activation')
run([policy], 'restart requires capacity pressure and sustained waste; recommendation is sticky')
print(f'{len(checks)} compatibility checks passed')
