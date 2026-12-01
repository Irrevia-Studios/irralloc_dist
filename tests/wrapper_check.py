#!/usr/bin/env python3
"""Compile and execute downstream Rust consumers of the existing allocator DSO."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from validation import require
from hardening import TARGET, configuration_environment, host_rust_flags
from toolchain import command_tools


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    args = parser.parse_args()
    out = Path(args.build_dir).resolve()
    require((out / 'build-complete.json').is_file(), "Validation failed: (out / 'build-complete.json').is_file()")
    configuration = json.loads((out / 'configuration.json').read_text())
    env = configuration_environment(os.environ, configuration)
    env.update(CARGO_NET_OFFLINE='true', RUSTC_BOOTSTRAP='1', IRRALLOC_LIB_DIR=str(out))
    flags = [*host_rust_flags(env), '-C', 'link-arg=-Wl,-rpath,' + str(out)]
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    env['RUSTFLAGS'] = shlex.join(flags)
    fixture = out / 'wrapper-fixtures'
    fixture.mkdir(exist_ok=True)
    env['IRRALLOC_RUST_INVOCATION_LOG'] = str(fixture / 'rust-invocations.jsonl')
    checks = []

    def run(command, label, extra=None):
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env={**env, **(extra or {})}, text=True,
                                capture_output=True, timeout=180)
        checks.append(dict(label=label, command=command, returncode=result.returncode,
                           passed=result.returncode == 0, stdout=result.stdout, stderr=result.stderr,
                           environment=extra or {}))
        (out / 'wrapper-results.json').write_text(json.dumps(dict(configuration=configuration,
            binary_sha256=hashlib.sha256((out / 'libirralloc.so').read_bytes()).hexdigest(),
            checks=checks), indent=2) + '\n')
        if result.returncode:
            raise SystemExit(label + ': ' + result.stdout + result.stderr)
        print('PASS ' + label, flush=True)
        return result.stdout

    manifest = ROOT / 'tests/rust-wrapper/Cargo.toml'
    built = run(['cargo', 'build', '--release', '--frozen', '--target', TARGET,
                 '--target-dir', fixture / 'cargo', '--manifest-path', manifest,
                 '--message-format=json'], 'build actual Rust global allocator consumer')
    artifacts = [json.loads(line) for line in built.splitlines() if line.strip()]
    artifacts = [item for item in artifacts if item.get('reason') == 'compiler-artifact']
    binaries = [Path(item['executable']) for item in artifacts
                if item['manifest_path'] == str(manifest)
                and item['target']['name'] == 'irralloc-wrapper-fixture'
                and item.get('executable')]
    wrapper = ROOT / 'rust/irralloc-allocator/Cargo.toml'
    libraries = [Path(name) for item in artifacts
                 if item['manifest_path'] == str(wrapper)
                 and item['target']['name'] == 'irralloc_allocator'
                 for name in item['filenames'] if name.endswith('.rlib')]
    require(len(binaries) == 1 and binaries[0].is_file(),
            'Cargo must report exactly one Rust wrapper executable')
    require(len(libraries) == 1 and libraries[0].is_file(),
            'Cargo must report exactly one allocator wrapper archive')
    binary, library = binaries[0], libraries[0]
    dynamic = run(['llvm-readelf', '-dW', binary], 'inspect Rust startup dependency')
    require('Shared library: [libirralloc.so]' in dynamic, "Validation failed: 'Shared library: [libirralloc.so]' in dynamic")
    run(['rustc', '--edition=2024', '--crate-type=rlib', '--target', TARGET, *host_rust_flags(env),
         '-L', 'dependency=' + str(library.parent), '--extern', 'irralloc_allocator=' + str(library),
         ROOT / 'tests/wrapper_nostd.rs', '-o', fixture / 'nostd.rlib'], 'compile no_std downstream consumer')
    shim = fixture / 'fault_shim.so'
    run([env['CC'], '-std=c17', '-O2', '-Wall', '-Wextra', '-Werror', '-fPIC', '-shared',
         ROOT / 'tests/fault_shim.c', '-o', shim], 'compile native allocation fault injector')
    run([binary], 'Rust alignment, zeroing, growth/shrink, failed resize and real Box/Vec/threads',
        {'LD_PRELOAD': str(shim)})
    run(['cargo', 'clippy', '--no-deps', '--release', '--frozen', '--target', TARGET,
         '--target-dir', fixture / 'cargo', '--manifest-path', wrapper, '--', '-D', 'warnings'],
        'wrapper all five Clippy groups with no dependencies and denied warnings')
    for path in (wrapper, manifest):
        run(['cargo', 'fmt', '--manifest-path', path, '--', '--check'], 'format ' + str(path.relative_to(ROOT)))
    print(str(len(checks)) + ' Rust wrapper checks passed')


if __name__ == '__main__':
    main()
