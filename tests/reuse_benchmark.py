#!/usr/bin/env python3
"""Compare production slot-reuse costs and simulated typed access assurances."""
import argparse
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import command_tools, configure_tools
from validation import completed_configuration, require


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='append', required=True, metavar='LABEL=DIR')
    parser.add_argument('--output', required=True)
    parser.add_argument('--trials', type=int, default=7)
    parser.add_argument('--operations', type=int, default=65536,
                        help='Timed allocation/free pairs per worker, a positive multiple of 64')
    parser.add_argument('--sizes', type=int, nargs='+', default=[0, 16, 128, 500, 4096])
    parser.add_argument('--threads', type=int, nargs='+', default=[1, 4])
    parser.add_argument('--batches', type=int, nargs='+', default=[1, 64])
    parser.add_argument('--modes', type=int, nargs='+', default=[0, 1, 2],
                        help='0 generic, 1 known typed, 2 known typed with complete assurances')
    args = parser.parse_args()
    require(args.trials >= 3, 'At least three trials are required')
    require(args.operations > 0 and args.operations % 64 == 0,
            'Operations must be a positive multiple of 64')
    require(all(n >= 0 for n in args.sizes), 'Sizes must be nonnegative')
    require(all(1 <= n <= 16 for n in args.threads), 'Threads must be in 1..16')
    require(all(n in (1, 64) for n in args.batches), 'Batches must be 1 or 64')
    require(all(n in (0, 1, 2) for n in args.modes), 'Modes must be 0, 1 or 2')
    for values in (args.sizes, args.threads, args.batches, args.modes):
        require(len(values) == len(set(values)), 'Workload values must not repeat')
    builds = {}
    for value in args.build:
        label, separator, directory = value.partition('=')
        require(separator and label and directory and label not in builds,
                'Builds require unique LABEL=DIR arguments')
        builds[label] = Path(directory).resolve()
    require(len(builds) >= 2, 'At least two builds are required')
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=False)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith('CONFIG_') and k not in ('LD_PRELOAD', 'LLVM_PROFILE_FILE')}
    configure_tools(env, out / 'toolchain.json')
    quota = Path('/sys/fs/cgroup/cpu.max')
    record = dict(format=1, complete=False, trials=args.trials,
                  compiler_managed_counted_ownership=False,
                  warmup_pairs_per_worker=16384,
                  source_sha256={name: digest(ROOT / 'tests' / name) for name in
                                 ('reuse_bench.c', 'reuse_benchmark.py', 'fixture_number.h')},
                  cpu_affinity=sorted(os.sched_getaffinity(0)),
                  cpu_quota=quota.read_text().strip() if quota.is_file() else None,
                  libraries={}, commands=[], measurements=[], summary=[])

    def save():
        temporary = out / 'results.json.tmp'
        temporary.write_text(json.dumps(record, indent=2) + '\n')
        temporary.replace(out / 'results.json')

    def run(command):
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True,
                                text=True, timeout=180)
        record['commands'].append(dict(command=command, returncode=result.returncode,
                                       stdout=result.stdout, stderr=result.stderr))
        if result.returncode:
            save()
            raise SystemExit(result.stdout + result.stderr)
        return result.stdout

    binaries = {}
    common = None
    layout_seed = None
    for index, (label, directory) in enumerate(builds.items()):
        configuration = completed_configuration(directory)
        require(configuration.get('CONFIG_RUST_UB_CHECKS', 'false') == 'false',
                'Use production builds with Rust UB/debug instrumentation disabled')
        require(not (directory / 'profile').exists(), 'Use unprofiled production builds')
        selected = {k: v for k, v in configuration.items() if k != 'CONFIG_CANARY_CACHE'}
        if common is None:
            common = selected
        require(selected == common, 'All process and build policies must match except canary caching')
        hardening = json.loads((directory / 'hardening.json').read_text())
        flags = hardening['rust_flags']
        require(not any('profile-generate' in value for value in flags),
                'Do not benchmark compiler-counter instrumentation')
        seeds = [value for value in flags if value.startswith('layout-seed=')]
        require(len(seeds) == 1, 'Build must record one layout seed')
        if layout_seed is None:
            layout_seed = seeds[0]
        require(seeds[0] == layout_seed, 'Use the same layout seed for all builds')
        library = directory / 'libirralloc.so'
        record['libraries'][label] = dict(
            path=str(library), sha256=digest(library), configuration=configuration,
            hardening=hardening,
            source=json.loads((directory / 'build-source.json').read_text()))
        binary = out / ('workload-' + str(index))
        run([env['CC'], '-std=c17', '-O2', '-fno-builtin', '-fPIE', '-pie',
             '-Wall', '-Wextra', '-Werror', '-I', ROOT / 'include',
             ROOT / 'tests/reuse_bench.c', library, '-Wl,-rpath,' + str(directory),
             '-lpthread', '-ldl', '-o', binary])
        record['libraries'][label]['fixture_binary_sha256'] = digest(binary)
        binaries[label] = binary

    cases = [(mode, size, threads, batch)
             for size, threads, batch in itertools.product(args.sizes, args.threads, args.batches)
             for mode in args.modes]
    labels = list(builds)
    save()
    for trial in range(args.trials):
        offset = trial % len(labels)
        order = labels[offset:] + labels[:offset]
        # Reverse after a complete rotation, so two-build comparisons also
        # alternate which library runs first instead of cancelling the offset.
        if (trial // len(labels)) % 2:
            order.reverse()
        # Keep the three API/assurance modes adjacent for each workload and
        # reverse their order, along with the workload order, on alternate trials.
        trial_cases = cases if trial % 2 == 0 else reversed(cases)
        for mode, size, threads, batch in trial_cases:
            for label in order:
                row = json.loads(run([binaries[label], mode, size, threads, batch, args.operations]))
                require(tuple(row[key] for key in ('mode', 'size', 'threads', 'batch', 'operations'))
                        == (mode, size, threads, batch, args.operations * threads),
                        'Fixture returned a different workload')
                require(Path(row['provider']).resolve() == builds[label] / 'libirralloc.so',
                        'Unexpected allocator provider')
                require(math.isfinite(row['seconds']) and row['seconds'] > 0,
                        'Invalid fixture duration')
                record['measurements'].append(dict(label=label, trial=trial, **row))
        save()
        print(f'Completed interleaved trial {trial + 1}/{args.trials}', flush=True)
    for mode, size, threads, batch in cases:
        item = dict(mode=mode, size=size, threads=threads, batch=batch, builds={})
        for label in labels:
            values = [row['seconds'] * 1e9 / row['operations'] for row in record['measurements']
                      if (row['label'], row['mode'], row['size'], row['threads'], row['batch'])
                      == (label, mode, size, threads, batch)]
            require(len(values) == args.trials, 'Incomplete measurement group')
            q1, _, q3 = statistics.quantiles(values, n=4, method='inclusive')
            item['builds'][label] = dict(median_ns=statistics.median(values),
                                         q1_ns=q1, q3_ns=q3,
                                         min_ns=min(values), max_ns=max(values))
        baseline = item['builds'][labels[0]]['median_ns']
        item['median_ratios'] = {label: item['builds'][label]['median_ns'] / baseline
                                 for label in labels[1:]}
        record['summary'].append(item)
    record['complete'] = True
    save()
    print(f'Completed {len(cases)} workload groups; results in {out / "results.json"}')


if __name__ == '__main__':
    main()
