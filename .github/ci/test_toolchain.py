#!/usr/bin/env python3
"""Regression checks for compiler archive decoding and container Git ownership."""
import contextlib
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location('ci_toolchain', Path(__file__).with_name('toolchain.py'))
TOOLCHAIN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TOOLCHAIN)


class Bootstrap(unittest.TestCase):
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
                           'import sys; print("stdout diagnostic"); '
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
