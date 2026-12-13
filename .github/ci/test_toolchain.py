#!/usr/bin/env python3
"""Regression checks for compiler archive decoding and container Git ownership."""
import contextlib
import hashlib
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('ci_toolchain', Path(__file__).with_name('toolchain.py'))
TOOLCHAIN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TOOLCHAIN)


class Bootstrap(unittest.TestCase):
    def test_signature_downloads_require_matching_pins(self):
        signature = b'detached signature bytes'
        expected = hashlib.sha256(signature).hexdigest()

        def fetch(command):
            self.assertEqual(command[0], 'curl')
            command[-1].write_bytes(signature)

        cases = [
            ('https://example.invalid/manifest.asc', 'renamed'),
            ('https://example.invalid/manifest%2ESIG?download=1', 'renamed'),
            ('https://example.invalid/download', 'manifest.sig'),
        ]
        for url, filename in cases:
            with self.subTest(url=url, filename=filename), tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary) / filename
                with patch.object(TOOLCHAIN, 'run', side_effect=fetch) as run:
                    with self.assertRaisesRegex(SystemExit, 'Missing SHA-256 pin'):
                        TOOLCHAIN.download(url, path)
                    run.assert_not_called()
                    with self.assertRaisesRegex(SystemExit, 'Checksum mismatch'):
                        TOOLCHAIN.download(url, path, sha256='0' * 64)
                    self.assertEqual(TOOLCHAIN.download(url, path, sha256=expected), path)

    def test_manifest_signature_mismatch_stops_before_gpg(self):
        def download(command):
            self.assertEqual(command[0], 'curl')
            command[-1].write_bytes(b'unexpected download')

        for mode in ('stable', '--loom', '--kani', '--miri'):
            arguments = [] if mode == 'stable' else [mode]
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temporary:
                with (patch.object(sys, 'argv', ['toolchain.py', *arguments]),
                      patch.dict(os.environ, RUNNER_TEMP=temporary),
                      patch.object(TOOLCHAIN, 'run', side_effect=download) as run,
                      self.assertRaisesRegex(SystemExit, r'Checksum mismatch: manifest\.toml\.asc')):
                    TOOLCHAIN.main()
                self.assertEqual(run.call_count, 2)

    def test_expired_release_status_cannot_authenticate_downloads(self):
        key = '108F66205EAEB0AAA8DD5E1C85AB96E6FA1BE5FE'
        valid = '[GNUPG:] VALIDSIG ' + key + ' 2026-11-14 1794614400 0 4 0 1 10 00\n'
        self.assertTrue(TOOLCHAIN.verified_primary(valid, key))
        self.assertFalse(TOOLCHAIN.verified_primary(valid + '[GNUPG:] EXPKEYSIG expired\n', key))
        self.assertFalse(TOOLCHAIN.verified_primary(valid + '[GNUPG:] REVKEYSIG revoked\n', key))

    def test_subprocess_failure_retains_diagnostics(self):
        output = io.StringIO()
        with contextlib.redirect_stderr(output), self.assertRaises(subprocess.CalledProcessError):
            TOOLCHAIN.run([sys.executable, '-c',
                           'import sys; print("stdout diagnostic"); ' +
                           'print("stderr diagnostic", file=sys.stderr); sys.exit(7)'])
        self.assertIn('stdout diagnostic', output.getvalue())
        self.assertIn('stderr diagnostic', output.getvalue())

    def test_release_sized_zstd_window(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            payload = b'verified compiler fixture\n'
            data = io.BytesIO()
            with tarfile.open(fileobj=data, mode='w') as archive:
                for name in ['release/include', 'release/lib/clang',
                             'release/lib/x86_64-unknown-linux-gnu']:
                    directory = tarfile.TarInfo(name)
                    directory.type = tarfile.DIRTYPE
                    directory.mode = 0o755
                    archive.addfile(directory)
                files = ['release/bin/' + name for name in TOOLCHAIN.llvm_tools()]
                files += ['release/include/header.h', 'release/lib/clang/23/include/stddef.h',
                          'release/lib/x86_64-unknown-linux-gnu/runtime.a',
                          'release/lib/LLVMPolly.so', 'release/bin/unused-tool',
                          'release/lib/unused-sdk.a']
                for name in files:
                    member = tarfile.TarInfo(name)
                    member.size = len(payload)
                    archive.addfile(member, io.BytesIO(payload))
            compressed = subprocess.run(
                ['zstd', '--long=30', '--size-hint=1073741824', '--no-content-size', '-c'],
                input=data.getvalue(), capture_output=True, check=True)
            path = root / 'release.tar.zst'
            path.write_bytes(compressed.stdout)
            baseline = subprocess.run(['tar', '--zstd', '-tf', path], capture_output=True, text=True)
            self.assertNotEqual(baseline.returncode, 0)
            self.assertIn('Window size larger than maximum', baseline.stderr)
            destination = root / 'installed'
            destination.mkdir()
            TOOLCHAIN.extract_llvm(path, destination)
            self.assertEqual((destination / 'bin/clang').read_bytes(), payload)
            self.assertEqual((destination / 'lib/clang/23/include/stddef.h').read_bytes(), payload)
            self.assertFalse((destination / 'bin/unused-tool').exists())
            self.assertFalse((destination / 'lib/unused-sdk.a').exists())

    def test_only_checkout_is_trusted_with_different_owner(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            checkout, other = root / 'checkout', root / 'other'
            for repository in (checkout, other):
                subprocess.run(['git', 'init', '-q', repository], check=True)
            config = root / 'gitconfig'
            config.write_text('')
            env = dict(os.environ, GIT_CONFIG_GLOBAL=str(config), GIT_CONFIG_NOSYSTEM='1',
                       GIT_TEST_ASSUME_DIFFERENT_OWNER='1')
            def inspect(repository):
                return subprocess.run(['git', '-C', repository, 'ls-files'], env=env,
                                      capture_output=True, text=True)
            self.assertNotEqual(inspect(checkout).returncode, 0)
            self.assertEqual(TOOLCHAIN.checkout_config(root, checkout), config)
            self.assertEqual(inspect(checkout).returncode, 0)
            self.assertNotEqual(inspect(other).returncode, 0)
            values = subprocess.check_output(['git', 'config', '--file', config,
                                              '--get-all', 'safe.directory'], text=True)
            self.assertEqual(values.strip(), str(checkout.resolve()))


if __name__ == '__main__':
    unittest.main()
