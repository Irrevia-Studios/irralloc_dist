#!/usr/bin/env python3
"""Check container boundaries, complete suite plans and failure propagation."""
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('ci_container', Path(__file__).with_name('container.py'))
CI = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CI)
IMAGE = 'ubuntu:24.04@sha256:' + 'a' * 64


class Container(unittest.TestCase):
    def test_only_workspace_and_named_environment_are_forwarded(self):
        with patch.dict(os.environ, {'GITHUB_TOKEN': 'private-sentinel',
                                     'GH_TOKEN': 'private-sentinel',
                                     'SSH_AUTH_SOCK': 'private-sentinel'}):
            command = CI.container_command('native', 'ubuntu', IMAGE, Path('/ci/workspace'))
        self.assertEqual(command[:3], ['docker', 'run', '--rm'])
        self.assertIn('--pull=always', command)
        self.assertIn('--init', command)
        self.assertIn('--ulimit=core=0:0', command)
        self.assertIn('--security-opt=no-new-privileges', command)
        self.assertEqual(command.count('--mount'), 1)
        self.assertEqual(command[command.index('--mount') + 1],
                         'type=bind,source=/ci/workspace,target=/ci/workspace')
        self.assertNotIn('--privileged', command)
        self.assertNotIn('private-sentinel', ' '.join(command))
        self.assertNotIn('docker.sock', ' '.join(command))
        forwarded = [command[i + 1].split('=', 1)[0] for i, arg in enumerate(command) if arg == '--env']
        self.assertEqual(set(forwarded), set(CI.ENVIRONMENT) | {'CI_SUITE', 'DISTRO', 'LICENSE_PROVIDER'})
        self.assertEqual(command[-3:], [IMAGE, 'sh', '.github/ci/run.sh'])
        miri = CI.container_command('miri', 'ubuntu', IMAGE, model='tree')
        self.assertIn('MIRI_MODEL=tree', miri)

    def test_native_container_reserves_host_resources(self):
        limits = {'--cpus=1.5', '--memory=6g', '--memory-swap=6g'}
        self.assertLessEqual(limits, set(CI.container_command('native', 'ubuntu', IMAGE)))
        for suite in set(CI.SUITES) - {'native'}:
            with self.subTest(suite=suite):
                self.assertTrue(limits.isdisjoint(CI.container_command(suite, 'ubuntu', IMAGE)))

    def test_unpinned_external_and_mismatched_images_are_rejected(self):
        for image in ['ubuntu:24.04', 'ghcr.io/example/image@sha256:' + 'a' * 64,
                      'fedora:44@sha256:' + 'a' * 64, IMAGE + '; unexpected']:
            with self.subTest(image=image), self.assertRaises(ValueError):
                CI.container_command('native', 'ubuntu', image)
        with self.assertRaises(ValueError):
            CI.container_command('miri', 'arch', 'archlinux:base-devel@sha256:' + 'a' * 64)
        with self.assertRaises(ValueError):
            CI.container_command('native', 'ubuntu', IMAGE, Path('/ci/workspace,other'))
        with self.assertRaises(ValueError):
            CI.container_command('native', 'ubuntu', IMAGE, model='tree')
        with self.assertRaises(ValueError):
            CI.container_command('miri', 'ubuntu', IMAGE, model='unknown')
        with self.assertRaises(ValueError):
            CI.container_command('lint', 'ubuntu', IMAGE, model='tree')
        with self.assertRaises(ValueError):
            CI.container_command('lint', 'fedora', 'fedora:44@sha256:' + 'a' * 64)

    def test_native_distro_and_interpreter_scopes_are_retained(self):
        env = dict(IRRALLOC_CI_RUST='/verified/nightly', LICENSE_PROVIDER='debian')
        native = CI.suite_commands('native', env)
        self.assertEqual(native[-1][0][1:], ['packaging/check.py', '--build-dir', 'builds/ci-native'])
        distro = CI.suite_commands('distros', env)
        self.assertEqual([command[1] for command, _ in distro], [
            'tests/development_check.py', 'tests/reciprocal_check.py', 'build.py', 'verify.py',
            'build.py', 'verify.py', 'packaging/install.py', 'packaging/smoke.py', '.github/ci/packages.py'])
        self.assertNotIn('CONFIG_RUST_UB_CHECKS', distro[2][1])
        self.assertEqual(distro[4][1]['CONFIG_RUST_UB_CHECKS'], 'true')
        miri = CI.suite_commands('miri', env)
        self.assertEqual(miri[0][0][-2:], ['--seeds', '64'])
        self.assertIn('/verified/nightly', miri[0][0])
        selected = CI.suite_commands('miri', {**env, 'MIRI_MODEL': 'stacked'})
        self.assertEqual(selected[0][0][-2:], ['--models', 'stacked'])
        self.assertIn('64', selected[0][0])

    def test_lint_plan_does_not_build_or_run_native_and_interpreter_suites(self):
        lint = CI.suite_commands('lint', {})
        self.assertEqual(len(lint), 1)
        self.assertEqual(lint[0][0][1:], ['tests/lint_check.py', '--output', 'builds/ci-lint'])
        command = CI.container_command('lint', 'ubuntu', IMAGE)
        self.assertIn('CI_SUITE=lint', command)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'builds/ci-lint').mkdir(parents=True)
            with patch.object(CI, 'ROOT', root), self.assertRaisesRegex(SystemExit, 'must be fresh'):
                CI.run_inside('lint')

    def test_auxiliary_verification_suites_use_separate_outputs(self):
        env = {'IRRALLOC_CI_RUST': '/verified/rust', 'IRRALLOC_LLVM_ROOT': '/verified/llvm'}
        (asan, asan_env), = CI.suite_commands('asan', env)
        self.assertEqual(asan[1:], ['tests/asan_check.py', '--rust-root', '/verified/rust',
                                    '--llvm-root', '/verified/llvm', '--output', 'builds/ci-asan',
                                    '--leak-check'])
        self.assertEqual(asan_env, {})
        (tsan, tsan_env), = CI.suite_commands('tsan', env)
        self.assertEqual(tsan[1:], ['tests/tsan_check.py', '--rust-root', '/verified/rust',
                                    '--llvm-root', '/verified/llvm', '--output', 'builds/ci-tsan'])
        self.assertEqual(tsan_env, {})
        (kani, kani_env), = CI.suite_commands('kani', env)
        self.assertEqual(kani[1:], ['tests/kani_check.py', '--driver', 'kani-driver',
                                    '--output', 'builds/ci-kani'])
        self.assertEqual(kani_env['LD_LIBRARY_PATH'], '/verified/rust/lib:'
                         '/verified/rust/lib/rustlib/x86_64-unknown-linux-gnu/lib')
        (fetch, fetch_env), (test, test_env) = CI.suite_commands('loom', env)
        self.assertEqual(fetch[1:], ['fetch', '--locked', '--manifest-path', 'tests/loom/Cargo.toml'])
        self.assertEqual(fetch_env['CARGO_NET_OFFLINE'], 'false')
        self.assertEqual(fetch_env['RUSTC_WRAPPER'], '')
        self.assertEqual(test[1:], ['test', '--frozen', '--manifest-path',
                                    'tests/loom/Cargo.toml', '--target-dir', 'builds/ci-loom'])
        self.assertEqual(test_env['CARGO_NET_OFFLINE'], 'true')
        self.assertEqual(test_env['RUSTC_WRAPPER'], '')

    def test_suite_failure_stops_later_profiles(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            vendor_tree = 'a' * 64
            proof = root / '.github/ci/public-vendor-tree'
            proof.parent.mkdir(parents=True)
            proof.write_text(vendor_tree + '\n')
            settings = {**CI.ENVIRONMENT, 'GITHUB_ENV': str(root / 'env'),
                        'GITHUB_PATH': str(root / 'path')}
            calls = []

            def run(command, **kwargs):
                self.assertTrue(kwargs['check'])
                calls.append((command, kwargs['env']))
                if str(command[1]).endswith('/toolchain.py'):
                    Path(settings['GITHUB_ENV']).write_text(
                        '\nGIT_CONFIG_GLOBAL=/verified/gitconfig\nCARGO_HOME=/verified/cargo\n\n'
                        'IRRALLOC_CI_RUST=/verified/rust\n\n')
                    Path(settings['GITHUB_PATH']).write_text('/verified/llvm/bin\n/verified/rust/bin\n')
                if command[1] == 'verify.py':
                    report = root / 'builds/ci-production/verification-results.json'
                    report.parent.mkdir(parents=True)
                    report.write_text(json.dumps({'checks': [dict(
                        passed=False, label='nested timeout', stdout='inner progress\n', stderr='')]}))
                    raise subprocess.CalledProcessError(23, command)

            with (patch.object(CI, 'ROOT', root), patch.object(CI, 'ENVIRONMENT', settings),
                  patch.dict(os.environ, {'LICENSE_PROVIDER': 'debian'}),
                  patch.object(CI.subprocess, 'run', side_effect=run),
                  patch.object(CI.subprocess, 'check_output',
                               return_value=vendor_tree + '\n') as vendor_query,
                  patch('sys.stdout', new_callable=io.StringIO) as output):
                with self.assertRaises(subprocess.CalledProcessError):
                    CI.run_inside('distros')
            vendor_query.assert_called_once()
            self.assertEqual(vendor_query.call_args.args[0], ['git', 'rev-parse', 'HEAD:vendor'])
            self.assertIn(['git', 'diff', '--exit-code', 'HEAD', '--', 'vendor'],
                          [command for command, _ in calls])
            builds = [(command, env) for command, env in calls if command[1] == 'build.py']
            self.assertEqual(len(builds), 1)
            self.assertNotIn('CONFIG_RUST_UB_CHECKS', builds[0][1])
            self.assertTrue(builds[0][1]['PATH'].startswith('/verified/llvm/bin:/verified/rust/bin:'))
            self.assertEqual(calls[-1][0][1], 'verify.py')
            self.assertIn('inner progress', output.getvalue())

    def test_failed_report_diagnostics_are_bounded_and_tolerate_partial_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / 'builds/ci-native'
            output.mkdir(parents=True)
            (output / 'partial-results.json').write_text('{')
            (output / 'malformed-results.json').write_text('{"checks": 42}')
            (output / 'verification-results.json').write_text(json.dumps({'checks': [dict(
                passed=False, label='controlled failure', stdout='DROP_ME' + 'x' * 20000 + 'tail visible',
                stderr={'unexpected': 'object'})]}))
            with (patch.object(CI, 'ROOT', root),
                  patch('sys.stdout', new_callable=io.StringIO) as captured):
                CI.failed_reports()
            self.assertIn('tail visible', captured.getvalue())
            self.assertNotIn('DROP_ME', captured.getvalue())
            self.assertLess(len(captured.getvalue()), 17000)


if __name__ == '__main__':
    unittest.main()
