#!/usr/bin/env python3
"""Exercise instrumented allocator implementation code in standalone host fixtures."""
import argparse
from pathlib import Path
import subprocess
import sys

from miri_check import CONFIGURATION, POSITIVE_COMPLETION
from sanitizer_support import ROOT, TARGET, fixture_environment, run_fixture, rust_flags

sys.path.insert(0, str(ROOT))
from process_policy import limit_core_dumps
from rust_lint_policy import with_owned_rust_lints

ASAN_FAILURE = 86


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rust-root', type=Path, required=True)
    parser.add_argument('--llvm-root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--leak-check', action='store_true',
                        help='Enable LeakSanitizer on a host that supports process tracing')
    args = parser.parse_args()
    rust = args.rust_root.resolve() / 'bin'
    llvm = args.llvm_root.resolve() / 'bin'
    output = args.output.resolve()
    output.mkdir(parents=True)

    flags = rust_flags(llvm, 'address')
    env = fixture_environment(rust, llvm)
    env.update({'CONFIG_' + name: value for name, value in CONFIGURATION.items()})
    env.update(
        CARGO_ENCODED_RUSTFLAGS='\x1f'.join([
            *flags, '--cfg', 'chacha20_backend="soft"', '--cfg', 'poly1305_backend="soft"',
        ]),
        ASAN_OPTIONS=(f'detect_leaks={int(args.leak_check)}:halt_on_error=1:'
                      f'abort_on_error=0:exitcode={ASAN_FAILURE}'),
        LSAN_OPTIONS=f'exitcode={ASAN_FAILURE}',
        ASAN_SYMBOLIZER_PATH=str(llvm / 'llvm-symbolizer'),
    )
    limit_core_dumps()
    subprocess.run([rust / 'rustc', '-vV'], cwd=ROOT, env=env, check=True, timeout=30)

    for name in ('asan_probe', 'memory_bounds', 'padding_bounds'):
        binary = output / name
        command = with_owned_rust_lints(
            [rust / 'rustc', '--edition=2024', '--target', TARGET, *flags,
             ROOT / 'tests' / (name + '.rs'), '-o', binary])
        subprocess.run(command, cwd=ROOT, env=env, check=True, timeout=180)
        if name == 'asan_probe':
            run_fixture(binary, env, expected=ASAN_FAILURE,
                        diagnostics=(b'ERROR: AddressSanitizer: heap-buffer-overflow',))
            run_fixture(binary, env, 'use-after-free', expected=ASAN_FAILURE,
                        diagnostics=(b'ERROR: AddressSanitizer: heap-use-after-free',))
            if args.leak_check:
                run_fixture(binary, env, 'leak', expected=ASAN_FAILURE,
                            diagnostics=(b'ERROR: LeakSanitizer: detected memory leaks',))
        else:
            run_fixture(binary, env)

    cargo_output = output / 'cargo'
    subprocess.run([rust / 'cargo', 'build', '--frozen', '--release', '--target', TARGET,
                    '--manifest-path', ROOT / 'tests/miri/Cargo.toml',
                    '--target-dir', cargo_output, '--bin', 'allocator-model',
                    '--features', 'asan-checks'],
                   cwd=ROOT, env=env, check=True, timeout=300)
    model = cargo_output / TARGET / 'release' / 'allocator-model'
    run_fixture(model, env, diagnostics=(POSITIVE_COMPLETION,))
    for probe in ('asan-slot-padding', 'asan-adjacent-slot', 'asan-sample-guard',
                  'asan-retired-sample', 'asan-large-trim', 'asan-retired-large'):
        run_fixture(model, env, probe, expected=ASAN_FAILURE,
                    diagnostics=(b'ERROR: AddressSanitizer: use-after-poison',))


if __name__ == '__main__':
    main()
