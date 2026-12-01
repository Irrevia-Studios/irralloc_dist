#!/usr/bin/env python3
"""Check owned library lints and source formatting with the pinned compilers."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from hardening import host_rust_flags
from toolchain import command_tools, configure_tools
from process_policy import decoded_output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    report = out / 'lint-results.json'
    report.unlink(missing_ok=True)
    env = {key: value for key, value in os.environ.items()
           if not key.startswith('CONFIG_') and key not in
           ('LD_PRELOAD', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')}
    env.update(CARGO_NET_OFFLINE='true', CARGO_INCREMENTAL='0', RUSTC_BOOTSTRAP='1',
               CONFIG_RUST_UB_CHECKS='true')
    configure_tools(env, out / 'toolchain.json')
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join([
        '--cfg', 'chacha20_backend="soft"', '--cfg', 'poly1305_backend="soft"',
        *host_rust_flags(env)])
    checks = []
    report.write_text(json.dumps(dict(complete=False, checks=checks), indent=2) + '\n')

    def run(command, label, extra=None):
        command = command_tools(command, env)
        try:
            result = subprocess.run(command, cwd=ROOT, env={**env, **(extra or {})},
                                    capture_output=True, text=True, timeout=180)
        except subprocess.TimeoutExpired as error:
            checks.append(dict(label=label, command=command, passed=False,
                               returncode=None, timed_out=True, timeout_seconds=180,
                               stdout=decoded_output(error.stdout),
                               stderr=decoded_output(error.stderr)))
            report.write_text(json.dumps(dict(complete=False, checks=checks), indent=2) + '\n')
            raise SystemExit('Lint command timed out after 180 seconds: ' + label) from error
        checks.append(dict(label=label, command=command, passed=result.returncode == 0,
                           returncode=result.returncode, stdout=result.stdout, stderr=result.stderr))
        report.write_text(json.dumps(dict(complete=False, checks=checks), indent=2) + '\n')
        print(('PASS ' if result.returncode == 0 else 'FAIL ') + label, flush=True)
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr)

    for manifest, package in [('Cargo.toml', 'irralloc'), ('tests/primitives/Cargo.toml', None),
                               ('rust/irralloc-allocator/Cargo.toml', None),
                               ('tests/rust-wrapper/Cargo.toml', None)]:
        command = ['cargo', 'fmt', '--manifest-path', ROOT / manifest]
        if package:
            command += ['--package', package]
        run([*command, '--', '--check'], 'Rustfmt ' + manifest)
    run(['rustfmt', '--edition', '2024', '--check', *sorted(ROOT.glob('tests/*.rs'))],
        'Rustfmt standalone fixtures')
    native = sorted([*ROOT.glob('native/*.[ch]'), *ROOT.glob('native/*.cpp'),
                     *ROOT.glob('include/*.h'), *ROOT.glob('tests/*.[ch]'),
                     *ROOT.glob('tests/*.cpp')])
    run(['clang-format', '--dry-run', '--Werror', *native], 'clang-format owned C/C++')

    # tests/*.rs are standalone drivers, not Cargo integration tests. Root
    # --all-targets would incorrectly add std's test harness to no_std inputs.
    for backend in ('siphash', 'chacha', 'xor'):
        run(['cargo', 'clippy', '--lib', '--no-deps', '--release', '--frozen',
             '--target-dir', out / ('rust-' + backend), '--', '-D', 'warnings'],
            'Clippy allocator ' + backend, dict(CONFIG_CANARY_BACKEND=backend))
    run(['cargo', 'clippy', '--manifest-path', ROOT / 'rust/irralloc-allocator/Cargo.toml',
         '--lib', '--no-deps', '--release', '--frozen', '--target-dir', out / 'rust-adapter',
         '--', '-D', 'warnings'], 'Clippy Rust allocator adapter')
    report.write_text(json.dumps(dict(complete=True, checks=checks), indent=2) + '\n')
    print(str(len(checks)) + ' lint and formatting checks passed', flush=True)


if __name__ == '__main__':
    main()
