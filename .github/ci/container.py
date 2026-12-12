#!/usr/bin/env python3
"""Run trusted CI suites in fresh official containers on a prepared hosted VM."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SUITES = ('native', 'distros', 'miri', 'lint', 'asan', 'tsan', 'kani', 'loom')
FAMILIES = {'arch': 'archlinux', 'fedora': 'fedora', 'debian': 'debian', 'ubuntu': 'ubuntu'}
LICENSES = {'arch': 'arch', 'fedora': 'fedora', 'debian': 'debian', 'ubuntu': 'debian'}
ENVIRONMENT = dict(CARGO_NET_OFFLINE='true', CARGO_INCREMENTAL='0', CCACHE_DISABLE='1',
                   SCCACHE_DISABLE='1', RUSTUP_AUTO_INSTALL='0', PIP_NO_CACHE_DIR='1',
                   PYTHONDONTWRITEBYTECODE='1', RUNNER_TEMP='/tmp',
                   GITHUB_PATH='/tmp/ci-path', GITHUB_ENV='/tmp/ci-env')


def container_command(suite, distro, image, root=ROOT, model=None):
    if suite not in SUITES or distro not in FAMILIES:
        raise ValueError('Unknown suite or distribution')
    if suite != 'distros' and distro != 'ubuntu':
        raise ValueError('Non-distribution suites require the Ubuntu runner')
    if model not in (None, 'stacked', 'tree') or model and suite != 'miri':
        raise ValueError('Borrow-model selection is only valid for Miri')
    if not re.fullmatch(FAMILIES[distro] + r':[A-Za-z0-9_.-]+@sha256:[0-9a-f]{64}', image):
        raise ValueError('An official distribution image pinned by digest is required')
    root = Path(root).resolve()
    if ',' in str(root):
        raise ValueError('Workspace path cannot contain Docker mount separators')
    command = ['docker', 'run', '--rm', '--init', '--ulimit=core=0:0', '--pull=always',
               '--security-opt=no-new-privileges']
    if suite == 'native':
        # Reserve CPU and memory for the hosted runner and Docker daemon.
        command += ['--cpus=1.5', '--memory=6g', '--memory-swap=6g']
    command += ['--mount', f'type=bind,source={root},target={root}', '--workdir', str(root)]
    selected = {**ENVIRONMENT, 'CI_SUITE': suite, 'DISTRO': distro,
                'LICENSE_PROVIDER': LICENSES[distro]}
    if model:
        selected['MIRI_MODEL'] = model
    for key, value in selected.items():
        command += ['--env', key + '=' + value]
    return [*command, image, 'sh', '.github/ci/run.sh']


def suite_commands(suite, env):
    python = sys.executable
    if suite == 'lint':
        return [([python, 'tests/lint_check.py', '--output', 'builds/ci-lint'], {})]
    if suite == 'native':
        return [([python, 'build.py'], dict(CONFIG_NATIVE='false', BUILD_DIR='builds/ci-native')),
                ([python, 'packaging/check.py', '--build-dir', 'builds/ci-native'], {})]
    if suite == 'miri':
        command = [python, 'tests/miri_check.py', '--toolchain', env['IRRALLOC_CI_RUST'],
                   '--output', 'builds/ci-miri', '--seeds', '64']
        if env.get('MIRI_MODEL'):
            if env['MIRI_MODEL'] not in ('stacked', 'tree'):
                raise ValueError('Unknown Miri borrow model')
            command += ['--models', env['MIRI_MODEL']]
        return [(command, {})]
    if suite in ('asan', 'tsan'):
        command = [python, f'tests/{suite}_check.py', '--rust-root', env['IRRALLOC_CI_RUST'],
                   '--llvm-root', env['IRRALLOC_LLVM_ROOT'], '--output', f'builds/ci-{suite}']
        if suite == 'asan':
            command.append('--leak-check')
        return [(command, {})]
    if suite == 'kani':
        rust_lib = Path(env['IRRALLOC_CI_RUST']) / 'lib'
        libraries = (rust_lib, rust_lib / 'rustlib/x86_64-unknown-linux-gnu/lib')
        return [([python, 'tests/kani_check.py', '--driver', 'kani-driver', '--output', 'builds/ci-kani'],
                 {'LD_LIBRARY_PATH': os.pathsep.join(map(str, libraries))})]
    if suite == 'loom':
        cargo = str(Path(env['IRRALLOC_CI_RUST']) / 'bin/cargo')
        manifest = ['--manifest-path', 'tests/loom/Cargo.toml']
        return [
            ([cargo, 'fetch', '--locked', *manifest],
             {'RUSTC_WRAPPER': '', 'CARGO_NET_OFFLINE': 'false'}),
            ([cargo, 'test', '--frozen', *manifest, '--target-dir', 'builds/ci-loom'],
             {'RUSTC_WRAPPER': '', 'CARGO_NET_OFFLINE': 'true'}),
        ]
    if suite != 'distros':
        raise ValueError('Unknown suite')
    return [
        ([python, 'tests/development_check.py', '--source-archive', '--output', 'builds/ci-development'], {}),
        ([python, 'tests/reciprocal_check.py', '--output', 'builds/ci-reciprocal'], {}),
        ([python, 'build.py'], dict(CONFIG_NATIVE='false', BUILD_DIR='builds/ci-production')),
        ([python, 'verify.py', '--build-dir', 'builds/ci-production'], {}),
        ([python, 'build.py'], dict(CONFIG_NATIVE='false', CONFIG_RUST_UB_CHECKS='true',
                                  BUILD_DIR='builds/ci-ub')),
        ([python, 'verify.py', '--build-dir', 'builds/ci-ub'], {}),
        ([python, 'packaging/install.py', '--build-dir', 'builds/ci-production',
          '--pkgdir', 'builds/ci-stage', '--system-licenses', env['LICENSE_PROVIDER']], {}),
        ([python, 'packaging/smoke.py', '--library', str(ROOT / 'builds/ci-stage/usr/lib/libirralloc.so'),
          '--licensedir', str(ROOT / 'builds/ci-stage/usr/share/licenses/irralloc'),
          '--root', str(ROOT / 'builds/ci-stage'), '--output', 'builds/ci-smoke'], {}),
        ([python, '.github/ci/packages.py'], {}),
    ]


def run_inside(suite, model=None):
    env = {**os.environ, **ENVIRONMENT}
    if model:
        if suite != 'miri' or model not in ('stacked', 'tree'):
            raise ValueError('Invalid borrow-model selection')
        env['MIRI_MODEL'] = model
    for relative in ['builds/ci-native', 'builds/ci-production', 'builds/ci-ub',
                     'builds/ci-miri', 'builds/ci-development', 'builds/ci-reciprocal',
                     'builds/ci-stage', 'builds/ci-smoke', 'builds/ci-lint',
                     'builds/ci-asan', 'builds/ci-tsan', 'builds/ci-kani', 'builds/ci-loom']:
        if (ROOT / relative).exists():
            raise SystemExit('CI output must be fresh: ' + relative)
    for regression in ['test_toolchain.py', 'test_dependabot.py',
                       'test_process_policy.py', 'test_driver_timeouts.py',
                       'test_miri_driver.py', 'test_container.py']:
        subprocess.run([sys.executable, str(ROOT / '.github/ci' / regression)],
                       cwd=ROOT, env=env, check=True)
    command = [sys.executable, str(ROOT / '.github/ci/toolchain.py')]
    if suite in ('miri', 'kani', 'loom'):
        command.append('--' + suite)
    subprocess.run(command, cwd=ROOT, env=env, check=True)
    values = dict(line.split('=', 1) for line in Path(env['GITHUB_ENV']).read_text().splitlines()
                  if line.strip())
    if set(values) != {'GIT_CONFIG_GLOBAL', 'CARGO_HOME', 'IRRALLOC_CI_RUST'}:
        raise SystemExit('Unexpected toolchain environment entries')
    env.update(values)
    if suite in ('distros', 'native', 'asan', 'tsan', 'kani'):
        expected = (ROOT / '.github/ci/public-vendor-tree').read_text().strip()
        actual = subprocess.check_output(['git', 'rev-parse', 'HEAD:vendor'],
                                         cwd=ROOT, env=env, text=True).strip()
        if actual != expected:
            raise SystemExit('The vendor tree differs from the checked release snapshot')
        subprocess.run(['git', 'diff', '--exit-code', 'HEAD', '--', 'vendor'],
                       cwd=ROOT, env=env, check=True)
    if suite in ('distros', 'asan', 'tsan'):
        env['IRRALLOC_RUST_ROOT'] = env['IRRALLOC_CI_RUST']
        env['IRRALLOC_LLVM_ROOT'] = str(Path(Path(env['GITHUB_PATH']).read_text().splitlines()[0]).parent)
    env['PATH'] = os.pathsep.join(Path(env['GITHUB_PATH']).read_text().splitlines()) + os.pathsep + env['PATH']
    for command, extra in suite_commands(suite, env):
        print('CHECK ' + ' '.join(command), flush=True)
        try:
            subprocess.run(command, cwd=ROOT, env={**env, **extra}, check=True)
        except subprocess.CalledProcessError:
            failed_reports()
            raise


def failed_reports():
    """Expose bounded nested-fixture progress when a parent driver times out."""
    for path in sorted(ROOT.glob('builds/ci-*/**/*results.json')):
        try:
            report = json.loads(path.read_text())
        except (OSError, ValueError):
            continue
        if not isinstance(report, dict):
            continue
        checks = report.get('checks', report.get('commands', []))
        if not isinstance(checks, list):
            continue
        failures = [c for c in checks if isinstance(c, dict) and c.get('passed') is False]
        for check in failures[-1:]:
            print('FAILED REPORT ' + str(path.relative_to(ROOT)), flush=True)
            print(check.get('label', 'unlabeled check'), flush=True)
            for field in ('stdout', 'stderr', 'tail'):
                if isinstance(check.get(field), str) and check[field]:
                    print(check[field][-16384:], flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inside', action='store_true')
    parser.add_argument('--model', choices=['stacked', 'tree'])
    parser.add_argument('suite', choices=SUITES)
    parser.add_argument('distro', choices=sorted(FAMILIES))
    parser.add_argument('image', nargs='?')
    args = parser.parse_args()
    if args.inside:
        if args.image:
            parser.error('Inside execution does not accept an image')
        run_inside(args.suite, args.model)
    else:
        if not args.image:
            parser.error('An official image digest is required')
        subprocess.run(container_command(args.suite, args.distro, args.image, model=args.model), check=True)


if __name__ == '__main__':
    main()
