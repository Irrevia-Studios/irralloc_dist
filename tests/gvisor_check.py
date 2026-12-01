#!/usr/bin/env python3
"""Exercise gated gVisor syscall exceptions with a bounded native ABI shim."""
import argparse
import hashlib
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
from toolchain import command_tools, configure_tools


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    args = parser.parse_args()
    out = Path(args.build_dir).resolve()
    require((out / 'build-complete.json').is_file(), "Validation failed: (out / 'build-complete.json').is_file()")
    config = json.loads((out / 'configuration.json').read_text())
    library = out / 'libirralloc.so'
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(('CONFIG_', 'IRRALLOC_TEST_')) and k != 'LD_PRELOAD'}
    env.update(config)
    configure_tools(env)
    limit_core_dumps()
    shim, binary = out / 'gvisor-shim.so', out / 'gvisor-fixture'
    checks = []
    source_paths = ['build.rs', 'src/os.rs', 'src/free_policy.rs', 'src/runtime.rs',
                    'tests/gvisor.c', 'tests/gvisor_shim.c', 'tests/gvisor_check.py']
    record = dict(format=1, configuration=config, complete=False,
                  library_sha256=hashlib.sha256(library.read_bytes()).hexdigest(),
                  sources={p: hashlib.sha256((ROOT / p).read_bytes()).hexdigest() for p in source_paths},
                  checks=checks, scope='Linux x86-64 syscall shim; not a runsc execution')
    report = out / 'gvisor-results.json'

    def save():
        temporary = report.with_suffix('.json.tmp')
        temporary.write_text(json.dumps(record, indent=2) + '\n')
        temporary.replace(report)

    def run(command, label, expected=0, diagnostic=None, mode=None, absent=None,
            clock=None):
        command = command_tools(command, env)
        child = env.copy()
        if mode:
            child.update(IRRALLOC_TEST_GVISOR=mode, LD_PRELOAD=str(shim))
        if clock:
            child['IRRALLOC_TEST_CLOCK'] = clock
        result = subprocess.run(command, cwd=ROOT, env=child, text=True,
                                capture_output=True, timeout=60)
        passed = (result.returncode == expected and
                  (diagnostic is None or all(text in result.stderr for text in
                   ([diagnostic] if isinstance(diagnostic, str) else diagnostic))) and
                  (absent is None or absent not in result.stderr))
        checks.append(dict(label=label, command=command, mode=mode, clock=clock, expected=expected,
                           diagnostic=diagnostic, absent=absent, returncode=result.returncode,
                           stdout=result.stdout, stderr=result.stderr, passed=passed))
        save()
        if not passed:
            raise SystemExit(label + '\n' + result.stdout + result.stderr)
        print('PASS ' + label, flush=True)

    # C17 allocation conversions, fixed syscall ABI names and bounded fixture
    # buffers deliberately exclude only these named compatibility diagnostics.
    flags = ['-std=c17', '-O2', '-Weverything', '-Werror',
             '-Wno-declaration-after-statement', '-Wno-unsafe-buffer-usage',
             '-Wno-reserved-identifier', '-Wno-pre-c11-compat', '-Wno-implicit-void-ptr-cast']
    run(['clang', *flags, '-shared', '-fPIC', ROOT / 'tests/gvisor_shim.c', '-o', shim],
        'compile gVisor syscall shim')
    run(['clang', *flags, '-I', ROOT / 'include', ROOT / 'tests/gvisor.c', library,
         shim, '-Wl,-rpath,' + str(out), '-o', binary], 'compile gVisor allocation fixture')
    enabled = config.get('CONFIG_GVISOR_COMPAT', 'true') == 'true'
    enforced = config.get('CONFIG_ENFORCE_METADATA') == 'true'
    notices = {'wipe': 'raw fork/clone authority wipe unavailable',
               'noexec': 'policy memfd lacks an execution seal',
               'future': 'future writable policy mappings are not kernel-sealed',
               'future-reject': 'future writable policy mappings are not kernel-sealed',
               'purge': 'purge uses MADV_DONTNEED'}
    for mode in ['native', 'all', 'wipe', 'noexec', 'future', 'future-reject', 'purge',
                 'no-marker', 'wrong-fs', 'wrong-content', 'error']:
        success = not enforced and (mode == 'native' or enabled and mode in
                                    {'all', 'wipe', 'noexec', 'future', 'future-reject', 'purge'})
        diagnostic = None
        absent = None
        if enforced:
            if mode in {'no-marker', 'wrong-fs', 'wrong-content'}:
                # Unrecognized runtimes retain Linux requirements and can fail
                # at mandatory fork advice before state/MPK initialization.
                diagnostic = 'failed to clear policy authority across fork'
            elif mode == 'native':
                diagnostic = 'CONFIG_ENFORCE_METADATA requires MPK'
            else:
                diagnostic = 'gVisor pkey_alloc failed'
            absent = 'gVisor compatibility:'
        elif success and mode != 'native':
            diagnostic = list(notices.values()) if mode == 'all' else notices[mode]
        elif success:
            absent = 'gVisor compatibility:'
        else:
            diagnostic = 'fatal allocator error:'
            absent = 'gVisor compatibility:'
        run([binary], 'gVisor policy gate ' + mode, 0 if success else -signal.SIGABRT,
            diagnostic, mode, absent)
    if not enforced:
        # The production clock now crosses libc rather than our syscall symbol.
        # Exercise that boundary even when runtime compatibility is disabled.
        for clock in ['fixed', 'fallback', 'error', 'negative', 'status-error',
                      'status-negative']:
            diagnostic = ('monotonic clock unavailable' if 'error' in clock else
                          'invalid monotonic clock' if 'negative' in clock else None)
            run([binary], 'libc monotonic clock ' + clock,
                -signal.SIGABRT if diagnostic else 0, diagnostic, mode='native', clock=clock)
    checks.append(dict(label='gVisor syscall compatibility checks completed', passed=True))
    record['complete'] = True
    save()
    print(str(len(checks)) + ' gVisor syscall checks passed', flush=True)


if __name__ == '__main__':
    main()
