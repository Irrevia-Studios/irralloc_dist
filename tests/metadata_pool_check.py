#!/usr/bin/env python3
"""Verify a deliberately tiny type pool with an already completed local build."""
import argparse
import json
import os
import pathlib
import shlex
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import command_tools
from hardening import TARGET, configure_rust, configuration_environment
from validation import completed_build, require

parser = argparse.ArgumentParser()
parser.add_argument('--build-dir', required=True)
args = parser.parse_args()
out = pathlib.Path(args.build_dir).resolve()
configuration, _, marker = completed_build(out)
for name, expected in [('CONFIG_TYPE_METADATA_REGION_SIZE', '4096'),
                       ('CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH', '0'),
                       ('CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH', '0')]:
    require(configuration.get(name) == expected,
            'Metadata-pool verification requires ' + name + '=' + expected)
env = os.environ.copy()
env = configuration_environment(env, configuration)
configure_rust(env, configuration.get('CONFIG_NATIVE', 'true') == 'true')
flags = json.loads((out / 'hardening.json').read_text())['rust_flags']
env['RUSTFLAGS'] = shlex.join(flags)
env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
records = []


def run(command, expected=0):
    command = command_tools(command, env)
    start = time.monotonic()
    result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True,
                            text=True, timeout=180)
    records.append(dict(command=command, returncode=result.returncode,
                        stdout=result.stdout, stderr=result.stderr,
                        passed=result.returncode == expected,
                        seconds=time.monotonic() - start))
    (out / 'metadata-pool-results.json').write_text(
        json.dumps(dict(configuration=configuration, binary_sha256=marker['binary_sha256'],
                        checks=records), indent=2) + '\n')
    if result.returncode != expected:
        raise SystemExit(result.stdout + result.stderr)


binary = out / 'type_pool'
run([env.get('CC', 'clang'), '-std=c17', '-O2', '-fno-builtin', '-Wall', '-Wextra',
     '-Werror', '-I', ROOT / 'include', ROOT / 'tests/type_pool.c', out / 'libirralloc.so',
     '-Wl,-rpath,' + str(out), '-o', binary])
run([binary])
for mode in ['compiler', 'privileged', 'compiler-privileged']:
    run([binary, mode])
run(['cargo', 'clippy', '--no-deps', '--release', '--frozen', '--target', TARGET,
     '--target-dir', out / 'rust', '--', '-W', 'clippy::all', '-W', 'clippy::pedantic',
     '-W', 'clippy::nursery', '-W', 'clippy::cargo', '-W', 'clippy::restriction',
     '-D', 'warnings'])
print('Tiny metadata pool: typed list heads fit, exhaustion is bounded, existing/generic allocations continue; Clippy passes.')
