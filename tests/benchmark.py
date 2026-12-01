#!/usr/bin/env python3
"""Compare completed production builds using interleaved repeated workloads."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import configure_tools, command_tools
from hardening import cxx_assertion_flags


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline-dir', required=True)
    parser.add_argument('--current-dir', required=True)
    parser.add_argument('--output', default=str(ROOT / 'builds/benchmark'))
    parser.add_argument('--trials', type=int, default=7)
    parser.add_argument('--vary-canary-backend', action='store_true',
                        help='Permit comparing production canary selections; other allocator settings stay default')
    parser.add_argument('--vary-adjacent-policy', action='store_true',
                        help='Permit comparing always/sampled adjacency policies with other settings retained')
    args = parser.parse_args()
    if args.trials < 3:
        parser.error('At least three trials are required')
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(('CONFIG_', 'FIXTURE_BENCH_')) and k != 'LD_PRELOAD'}
    configure_tools(env)
    records = {'format': 1, 'trials': args.trials, 'commands': [], 'libraries': {},
               'measurements': [], 'summary': [],
               'fixture_sha256': hashlib.sha256((ROOT / 'tests/type_bench.cpp').read_bytes()).hexdigest(),
               'cpu_affinity': sorted(os.sched_getaffinity(0)),
               'cpu_quota': Path('/sys/fs/cgroup/cpu.max').read_text().strip()}

    def run(command, extra=None):
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env={**env, **(extra or {})},
                                capture_output=True, text=True, timeout=180)
        records['commands'].append(dict(command=command, environment=extra or {},
                                        returncode=result.returncode,
                                        stdout=result.stdout, stderr=result.stderr))
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr)
        return result.stdout

    binaries = {}
    for label, directory in [('baseline', args.baseline_dir), ('current', args.current_dir)]:
        directory = Path(directory).resolve()
        library = directory / 'libirralloc.so'
        configuration = json.loads((directory / 'configuration.json').read_text())
        permitted = {'CONFIG_POLLY', 'CONFIG_NATIVE'}
        if args.vary_canary_backend:
            permitted.add('CONFIG_CANARY_BACKEND')
        if args.vary_adjacent_policy:
            permitted.update({'CONFIG_ADJACENT_CANARY_ALWAYS', 'CONFIG_ADJACENT_CANARY_SAMPLE_RATE'})
        if {key: value for key, value in configuration.items() if key not in permitted}:
            raise SystemExit('Use default allocator settings except the selected comparison controls')
        if not (directory / 'build-complete.json').is_file():
            raise SystemExit('Build is incomplete: ' + str(directory))
        records['libraries'][label] = dict(path=str(library), configuration=configuration,
                                           hardening=json.loads((directory / 'hardening.json').read_text()),
                                           sha256=hashlib.sha256(library.read_bytes()).hexdigest())
        binary = out / (label + '-bench')
        run([env.get('CXX', 'clang++'), '-std=c++17', '-O2', '-fno-builtin',
             *cxx_assertion_flags(env),
             '-Weverything', '-Werror', '-Wno-reserved-identifier', '-Wno-c++98-compat',
             '-Wno-c++98-compat-pedantic', '-I', ROOT / 'include',
             ROOT / 'tests/type_bench.cpp', library, '-Wl,-rpath,' + str(directory),
             '-lpthread', '-o', binary])
        records['libraries'][label]['fixture_binary_sha256'] = hashlib.sha256(binary.read_bytes()).hexdigest()
        binaries[label] = binary

    if (records['libraries']['baseline']['configuration'].get('CONFIG_NATIVE', 'true') !=
            records['libraries']['current']['configuration'].get('CONFIG_NATIVE', 'true')):
        raise SystemExit('Use the same native/baseline CPU selection for both builds')

    # Alternate ordering to reduce systematic warm-up/load bias; no pinning or
    # claim of a controlled dedicated CPU is made for this shared environment.
    for trial in range(args.trials):
        for threads in [1, 4]:
            for label in (['baseline', 'current'] if trial % 2 == 0 else ['current', 'baseline']):
                extra = {'FIXTURE_BENCH_THREADS': '1'} if threads == 4 else {}
                for line in run([binaries[label]], extra).splitlines():
                    records['measurements'].append(dict(label=label, trial=trial, **json.loads(line)))
    for label, binary in binaries.items():
        for typed in [False, True]:
            extra = {'FIXTURE_BENCH_SPARSE': '1'}
            if not typed:
                extra['FIXTURE_BENCH_GENERIC'] = '1'
            records['measurements'].append(dict(label=label, **json.loads(run([binary], extra))))
    for typed in [False, True]:
        for size in [16, 128, 500]:
            for threads in [1, 4]:
                item = dict(typed=typed, size=size, threads=threads)
                for label in binaries:
                    values = [m['seconds'] for m in records['measurements']
                              if m['label'] == label and m.get('size') == size
                              and m.get('threads') == threads and m['typed'] == typed]
                    item[label] = dict(min_seconds=min(values), median_seconds=statistics.median(values),
                                       max_seconds=max(values))
                item['current_to_baseline_median'] = (item['current']['median_seconds'] /
                                                       item['baseline']['median_seconds'])
                records['summary'].append(item)
                print(json.dumps(item), flush=True)
    (out / 'benchmark-results.json').write_text(json.dumps(records, indent=2) + '\n')


if __name__ == '__main__':
    main()
