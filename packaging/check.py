#!/usr/bin/env python3
"""Run package, development, matrix and cross-language checks offline."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    args = parser.parse_args()
    build = Path(args.build_dir).resolve()
    env = {**os.environ, 'CARGO_NET_OFFLINE': 'true'}
    checks = build / 'package-checks'
    checks.mkdir(parents=True, exist_ok=True)
    report = dict(complete=False, commands=[])

    def save():
        (checks / 'completion.json').write_text(json.dumps(report, indent=2) + '\n')

    save()

    def run(driver, *arguments, selected=None):
        command = [sys.executable, str(ROOT / driver), *map(str, arguments)]
        print('CHECK ' + ' '.join(command), flush=True)
        started = time.monotonic()
        result = subprocess.run(command, cwd=ROOT, env=selected or env, check=False)
        report['commands'].append(dict(command=command, returncode=result.returncode,
                                       seconds=time.monotonic() - started))
        save()
        result.check_returncode()

    # Development compilation/formatting/oracles apply to source archives too.
    # Historical tree/signature comparisons require the recorded Git objects.
    provenance = json.loads((ROOT / 'vendor/PROVENANCE.json').read_text())
    commits = {item['import_commit'] for item in provenance['repositories']}
    commits.update(patch['commit'] for item in provenance['repositories']
                   for patch in item.get('patches', []))
    probe = subprocess.run(['git', 'cat-file', '--batch-check'], cwd=ROOT, env=env,
                           input='\n'.join(sorted(commits)) + '\n', text=True,
                           capture_output=True, check=False)
    history = probe.returncode == 0 and all(
        len(line.split()) == 3 and line.split()[1] == 'commit'
        for line in probe.stdout.splitlines()) and len(probe.stdout.splitlines()) == len(commits)
    report['git_history_available'] = history
    run('tests/development_check.py', '--output', checks / 'development',
        *([] if history else ['--source-archive']))
    run('tests/reciprocal_check.py', '--output', checks / 'reciprocal')

    def profile(directory, selected):
        for driver in ['verify.py', 'tests/review_check.py', 'tests/compatibility_check.py',
                       'tests/gvisor_check.py', 'tests/rust_cfi_check.py']:
            run(driver, '--build-dir', directory, selected=selected)
        run('tests/siphash_check.py', '--output', directory / 'siphash', selected=selected)

    # Check the exact package build as well as independently rebuilt profiles.
    profile(build, env)
    run('tests/matrix.py', '--output', checks / 'matrix')
    libcxx = {**env, 'IRRALLOC_CXX_STDLIB': 'libc++'}
    run('tests/matrix.py', '--output', checks / 'libcxx',
        '--profiles', 'production', 'default-ub', selected=libcxx)
    no_cxx = checks / 'no-cxx'
    isolated = {key: value for key, value in env.items()
                if not key.startswith('CONFIG_') and key not in (
                    'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
                    'CARGO_TARGET_DIR', 'LD_PRELOAD')}
    isolated.update(CONFIG_NATIVE='false', CONFIG_RUST_UB_CHECKS='true',
                    CONFIG_CXX_ALLOCATOR='false', BUILD_DIR=str(no_cxx),
                    IRRALLOC_CXX_STDLIB='libstdc++')
    run('build.py', selected=isolated)
    profile(no_cxx, isolated)
    evidence = ['--profile', build, '--native', checks / 'matrix',
                '--libcxx', checks / 'libcxx', '--no-cxx', no_cxx,
                '--rust-cfi', build / 'rust-cfi-dispatch/rust-cfi-results.json',
                '--rust-cfi', no_cxx / 'rust-cfi-dispatch/rust-cfi-results.json']
    for family in ['matrix', 'libcxx']:
        for name in ['production', 'default-ub']:
            evidence += ['--rust-cfi', checks / family / ('rust-cfi-' + name) / 'rust-cfi-results.json']
    run('tests/evidence_check.py', *evidence, '--output', checks / 'evidence.json')
    report['complete'] = True
    save()


if __name__ == '__main__':
    main()
