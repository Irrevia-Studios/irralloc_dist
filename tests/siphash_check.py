#!/usr/bin/env python3
"""Compare the borrowed SipHash snapshot with pinned vectors and libsodium."""
import argparse
import ctypes
import ctypes.util
import hashlib
import json
import os
from pathlib import Path
import random
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import configure_tools, command_tools
from hardening import host_rust_flags


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--upstream', help='Separate checkout of the recorded upstream revision')
    parser.add_argument('--output', default=str(ROOT / 'builds/siphash-comparison'))
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    snapshot = ROOT / 'vendor/irralloc-siphash'
    provenance = json.loads((snapshot / 'UPSTREAM.json').read_text())
    env = {k: v for k, v in os.environ.items() if not k.startswith('CONFIG_')
           and k not in ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'LD_PRELOAD']}
    configure_tools(env)
    env.update(CARGO_NET_OFFLINE='true', RUSTC_BOOTSTRAP='1')
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join([
        '--cfg', 'chacha20_backend="soft"', '--cfg', 'poly1305_backend="soft"', *host_rust_flags(env)])
    command = command_tools(['cargo', 'build', '--release', '--frozen', '--manifest-path',
                             ROOT / 'tests/primitives/Cargo.toml', '--bin', 'siphash-vectors',
                             '--target-dir', out / 'rust'], env)
    result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True, timeout=180)
    (out / 'build.log').write_text(result.stdout + result.stderr)
    if result.returncode:
        raise SystemExit(result.stdout + result.stderr)

    cases = [(bytes(range(16)), bytes(range(length))) for length in range(64)]
    rng = random.Random(20261027)
    lengths = [0, 1, 7, 8, 9, 15, 16, 17, 23, 24, 25, 63, 64, 65,
               127, 128, 255, 256, 257, 511, 512, 1023, 1024, 4095, 4096]
    for _ in range(16):
        for length in lengths:
            cases.append((rng.randbytes(16), rng.randbytes(length)))
    library = ctypes.util.find_library('sodium')
    if not library:
        raise SystemExit('libsodium is required for independent SipHash comparison')
    sodium = ctypes.CDLL(library)
    function = sodium.crypto_shorthash_siphash24
    function.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_ulonglong, ctypes.c_void_p]
    expected = []
    for key, message in cases:
        output = ctypes.create_string_buffer(8)
        if function(output, message, len(message), key) != 0:
            raise SystemExit('libsodium SipHash failed')
        expected.append(int.from_bytes(output.raw, 'little'))
    request = ''.join(key.hex() + ' ' + message.hex() + '\n' for key, message in cases)
    executable = out / 'rust/release/siphash-vectors'
    result = subprocess.run([executable], input=request, capture_output=True, text=True,
                            env=env, timeout=90)
    actual = [int(value, 16) for value in result.stdout.splitlines()]
    if result.returncode or actual != expected:
        raise SystemExit('Borrowed SipHash differs from libsodium: ' + result.stderr)

    invalid_hex = ['a', '+1']
    for message in invalid_hex:
        malformed = subprocess.run([executable], input=bytes(16).hex() + ' ' + message + '\n',
                                   capture_output=True, text=True, env=env, timeout=10)
        if (malformed.returncode != 2 or malformed.stdout or
                'expected complete hexadecimal byte pairs' not in malformed.stderr):
            raise SystemExit('SipHash fixture accepted malformed hexadecimal input')

    upstream = None
    if args.upstream:
        path = Path(args.upstream).resolve()
        commit = subprocess.check_output(['git', '-C', path, 'rev-parse', 'HEAD'], text=True).strip()
        if commit != provenance['commit']:
            raise SystemExit('Select the exact pinned upstream commit')
        hashes = {name: sha(path / name) for name in provenance['source_files']}
        if hashes != provenance['source_files']:
            raise SystemExit('Pinned upstream files changed')
        source = (path / 'src/tests.rs').read_text().split('fn test_siphash_2_4()')[1].split('let k0')[0]
        rows = re.findall(r'\[((?:0x[0-9a-f]+,?\s*){8})\]', source)
        vectors = [int.from_bytes(bytes(int(v, 16) for v in re.findall(r'0x[0-9a-f]+', row)),
                                  'little') for row in rows]
        if len(vectors) != 64 or actual[:64] != vectors:
            raise SystemExit('Pinned upstream SipHash-2-4 vectors differ')
        upstream = dict(commit=commit, source_files=hashes, vectors=64)
    report = dict(complete=True, comparisons=len(cases), unaligned_offsets=list(range(8)),
                  rejected_hex_inputs=invalid_hex,
                  libsodium=library, upstream=upstream, build_command=command,
                  source_files={str(p.relative_to(ROOT)): sha(p) for p in
                                [Path(__file__).resolve(), ROOT / 'tests/siphash_vectors.rs',
                                 snapshot / 'src/lib.rs', snapshot / 'UPSTREAM.json']},
                  binary_sha256=sha(executable),
                  results_sha256=hashlib.sha256(result.stdout.encode()).hexdigest())
    (out / 'siphash-results.json').write_text(json.dumps(report, indent=2) + '\n')
    print(f'{len(cases)} SipHash comparisons pass, including 8 slice offsets and lengths above 255')


if __name__ == '__main__':
    main()
