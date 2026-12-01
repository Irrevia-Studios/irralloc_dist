#!/usr/bin/env python3
"""Compare every vendored reciprocal width with native integer division offline."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import configure_tools, command_tools


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', default=str(ROOT / 'builds/reciprocal-audit'))
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith('CONFIG_')
           and k not in ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'LD_PRELOAD']}
    env['CARGO_NET_OFFLINE'] = 'true'
    configure_tools(env, out / 'toolchain.json')
    library = out / 'libstrength_reduce.rlib'
    executable = out / 'wide-arithmetic'
    commands = [
        ['rustc', '--edition=2015', '--crate-name=strength_reduce', '--crate-type=rlib',
         '--forbid=unsafe_code', '-Dwarnings', '-Coverflow-checks=yes', '-Copt-level=3',
         ROOT / 'vendor/strength-reduce/src/lib.rs', '-o', library],
        ['rustc', '--edition=2024', '--forbid=unsafe_code', '-Dwarnings',
         '-Coverflow-checks=yes', '-Cdebug-assertions=yes', '-Copt-level=3',
         ROOT / 'tests/wide_arithmetic.rs', '--extern', 'strength_reduce=' + str(library),
         '-o', executable],
        [executable],
    ]
    records = []
    for command in commands:
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True,
                                text=True, timeout=180)
        records.append(dict(command=command, returncode=result.returncode,
                            stdout=result.stdout, stderr=result.stderr))
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr)
    sha = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
    sources = [Path(__file__).resolve(), ROOT / 'tests/wide_arithmetic.rs',
               *sorted((ROOT / 'vendor/strength-reduce/src').glob('*.rs'))]
    report = dict(complete=True, commands=records, binary_sha256=sha(executable),
                  sources={str(path.relative_to(ROOT)): sha(path) for path in sources},
                  limit='Finite integer-oracle cases, not a proof for every numerator/divisor')
    (out / 'results.json').write_text(json.dumps(report, indent=2) + '\n')
    print(records[-1]['stdout'], end='')


if __name__ == '__main__':
    main()
