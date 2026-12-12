#!/usr/bin/env python3
"""Verify ThreadSanitizer instrumentation and the production futex mutex."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

from sanitizer_support import ROOT, TARGET, fixture_environment, run_fixture, rust_flags

sys.path.insert(0, str(ROOT))
from process_policy import limit_core_dumps

TSAN_FAILURE = 87


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rust-root', type=Path, required=True)
    parser.add_argument('--llvm-root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    rust = args.rust_root.resolve() / 'bin'
    llvm = args.llvm_root.resolve() / 'bin'
    output = args.output.resolve()
    output.mkdir(parents=True)
    std_vendor = rust.parent / 'lib/rustlib/src/rust/library/vendor'
    if not std_vendor.is_dir():
        raise SystemExit('The selected Rust installation needs its matching vendored rust-src')
    cargo_home = output / 'cargo-home'
    cargo_home.mkdir()
    (cargo_home / 'config.toml').write_text(
        '[source.crates-io]\nreplace-with = "signed-rust-src-vendor"\n\n'
        '[source.signed-rust-src-vendor]\ndirectory = ' + json.dumps(str(std_vendor)) + '\n')

    env = fixture_environment(rust, llvm)
    env.update(CARGO_HOME=str(cargo_home), CARGO_ENCODED_RUSTFLAGS='\x1f'.join(rust_flags(llvm, 'thread')),
               TSAN_OPTIONS=(f'halt_on_error=1:exitcode={TSAN_FAILURE}:'
                             f'external_symbolizer_path={llvm / "llvm-symbolizer"}'))
    limit_core_dumps()
    subprocess.run([rust / 'rustc', '-vV'], cwd=ROOT, env=env, check=True, timeout=30)
    target_dir = output / 'cargo'
    subprocess.run([rust / 'cargo', 'build', '-Zbuild-std=std,panic_abort', '--frozen',
                    '--release', '--target', TARGET, '--target-dir', target_dir,
                    '--manifest-path', ROOT / 'tests/tsan/Cargo.toml'],
                   cwd=ROOT, env=env, check=True, timeout=600)
    binary = target_dir / TARGET / 'release' / 'tsan-gate'
    run_fixture(binary, env, diagnostics=(b'contended allocator futex handoff completed',))
    run_fixture(binary, env, 'race', expected=TSAN_FAILURE,
                diagnostics=(b'WARNING: ThreadSanitizer: data race', b'race_write'))


if __name__ == '__main__':
    main()
