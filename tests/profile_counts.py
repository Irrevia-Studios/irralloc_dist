#!/usr/bin/env python3
"""Collect separate LLVM IR counter profiles from a completed instrumented DSO."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import configure_tools
from validation import completed_configuration, require

WORKLOADS = [
    ('generic16', 'generic', 16, 200000, 1),
    ('generic500', 'generic', 500, 200000, 1),
    ('generic1000', 'generic', 1000, 200000, 1),
    ('private128', 'private', 128, 200000, 1),
    ('typed128', 'typed', 128, 200000, 1),
    ('burst16', 'generic', 16, 800, 256),
    ('large', 'generic', 200000, 2000, 1),
]


def counter_site(line, symbols):
    if 'atomicrmw add ptr ' not in line or '__profc_' not in line:
        return None
    pointer = line.split('atomicrmw add ptr ', 1)[1].rsplit(', i64 ', 1)[0]
    direct = re.fullmatch(r'@(__profc_[\w.$]+)', pointer)
    displaced = re.fullmatch(
        r'getelementptr(?: (?:inbounds|nuw|nusw))* \(i8, ptr @(__profc_[\w.$]+), i64 (\d+)\)',
        pointer)
    require(direct or displaced, 'Unsupported profiling counter pointer: ' + pointer)
    name = (direct or displaced)[1]
    if name not in symbols:
        return None
    offset = int(displaced[2]) if displaced else 0
    require(offset % 8 == 0, 'Unaligned profiling counter offset')
    index = offset // 8
    require(index < len(symbols[name]), 'Profiling counter offset exceeds the recorded array')
    return index, symbols[name][index]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    build = Path(args.build_dir).resolve()
    out = Path(args.output).resolve()
    configuration = completed_configuration(build)
    try:
        policy = json.loads((build / 'profiling.json').read_text())
    except (OSError, ValueError) as error:
        raise SystemExit('A completed IRRALLOC_PROFILE_DIR build is required: ' + str(error)) from error
    if not isinstance(policy, dict) or policy.get('kind') != 'llvm-ir':
        raise SystemExit('A completed IRRALLOC_PROFILE_DIR build is required')
    env = {k: v for k, v in os.environ.items()
           if k not in ('LD_PRELOAD', 'LLVM_PROFILE_FILE', 'LD_LIBRARY_PATH')}
    configure_tools(env)
    llvm = Path(env['CC']).parent
    source_record = build / 'build-source.json'
    records = {'build_sources': json.loads(source_record.read_text()) if source_record.is_file() else None,
               'library_sha256': hashlib.sha256((build / 'libirralloc.so').read_bytes()).hexdigest(),
               'collector_sources': {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
                                     for p in [ROOT / 'tests/profile_counts.py', ROOT / 'tests/profile_workload.c']},
               'configuration': configuration,
               'hardening': json.loads((build / 'hardening.json').read_text()),
               'profile_policy': policy, 'commands': [], 'workloads': []}
    # Validate inputs before reserving a new output. A new directory still
    # prevents aggregation with a previous collector execution.
    out.mkdir(parents=True, exist_ok=False)

    def run(command, extra=None):
        result = subprocess.run(list(map(str, command)), cwd=ROOT, env={**env, **(extra or {})},
                                capture_output=True, text=True, timeout=180)
        records['commands'].append(dict(command=list(map(str, command)), environment=extra or {},
                                        returncode=result.returncode, stderr=result.stderr))
        (out / 'results.json').write_text(json.dumps(records, indent=2) + '\n')
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr)
        return result.stdout

    binary = out / 'workload'
    run([env['CC'], '-std=c23', '-D_GNU_SOURCE', '-O2', '-fno-builtin',
         '-Wall', '-Wextra', '-Werror', '-I', ROOT / 'include',
         ROOT / 'tests/profile_workload.c', '-L', build, '-lirralloc', '-ldl', '-o', binary])
    records['fixture_sha256'] = hashlib.sha256(binary.read_bytes()).hexdigest()
    # Full-LTO builds put Rust/native counters in one preopt module. Retain
    # separate-module discovery for inspecting older recorded profiling builds.
    modules = [*build.glob('*.0.0.preopt.bc'),
               *build.glob('rust/**/libirralloc_rust.a(*irralloc_rust*.0.preopt.bc'),
               *build.glob('rust/**/libirralloc_rust.a(irralloc_siphash*.0.preopt.bc')]
    for i, module in enumerate(modules):
        run([llvm / 'llvm-dis', module, '-o', out / f'module-{i}.ll'])
    for name, mode, size, rounds, width in WORKLOADS:
        raw = out / (name + '-%p.profraw')
        measurement = json.loads(run([binary, mode, size, rounds, width], {
            'LD_PRELOAD': str(build / 'libirralloc.so'), 'LD_LIBRARY_PATH': str(build),
            'LLVM_PROFILE_FILE': str(raw)}))
        merged = out / (name + '.profdata')
        run([llvm / 'llvm-profdata', 'merge', *out.glob(name + '-*.profraw'), '-o', merged])
        counts = run([llvm / 'llvm-profdata', 'show', '--all-functions', '--counts', merged])
        (out / (name + '-counts.txt')).write_text(counts)
        functions = {}
        for function, values in re.findall(
                r'^  (.+):\n    Hash:.*\n    Counters:.*\n    Block counts: \[(.*?)\]', counts, re.M):
            functions[function] = [int(value) for value in values.split(', ') if value]
        (out / (name + '-counters.json')).write_text(json.dumps(functions, indent=2) + '\n')
        # Attach raw aggregate counter values to their actual IR update sites.
        symbols = {'__profc_' + key.replace('-', '_').replace(';', '_'): values
                   for key, values in functions.items()}
        sites = []
        for ir in sorted(out.glob('module-*.ll*')):
            function, block = '', 'entry'
            for line_number, line in enumerate(ir.read_text().splitlines(), 1):
                if line.startswith('define '):
                    function, block = line, 'entry'
                elif re.match(r'^[\w.]+:', line):
                    block = line.split(':', 1)[0]
                site = counter_site(line, symbols)
                if site is None:
                    continue
                index, count = site
                sites.append(dict(module=ir.name, line=line_number, function=function, block=block,
                                  index=index, count=count, update=line.strip()))
        (out / (name + '-sites.json')).write_text(json.dumps(sites, indent=2) + '\n')
        records['workloads'].append(dict(name=name, measurement=measurement, counter_functions=len(functions),
                                         mapped_update_sites=len(sites)))
        print(name + ': ' + str(len(functions)) + ' functions, ' + str(len(sites)) + ' mapped sites', flush=True)
    (out / 'results.json').write_text(json.dumps(records, indent=2) + '\n')


if __name__ == '__main__':
    main()
