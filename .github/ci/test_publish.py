#!/usr/bin/env python3
"""Reject altered package assets and superseded source commits before publishing."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('publisher', Path(__file__).with_name('publish.py'))
CI = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CI)
COMMIT = 'a' * 40


class Publisher(unittest.TestCase):
    def assets(self, root):
        for distro in CI.DISTROS:
            suffix = '.pkg.tar.zst' if distro == 'arch' else '.rpm' if distro == 'fedora' else '.deb'
            name = 'irralloc-' + distro + '-fixture' + suffix
            package = root / name
            package.write_bytes(distro.encode())
            checksum = hashlib.sha256(package.read_bytes()).hexdigest()
            (root / ('SHA256SUMS-' + distro)).write_text(checksum + '  ' + name + '\n')
            (root / ('provenance-' + distro + '.json')).write_text(json.dumps(dict(
                distro=distro, commit=COMMIT, repository=CI.REPOSITORY,
                installed_smoke_passed=True, package=name, sha256=checksum)))

    def test_complete_assets_and_tampering(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.assets(root)
            self.assertEqual(len(CI.verify_assets(root, COMMIT)), 12)
            next(root.glob('*.rpm')).write_bytes(b'altered')
            with self.assertRaisesRegex(SystemExit, 'checksum'):
                CI.verify_assets(root, COMMIT)

    def test_wrong_source_extra_asset_and_symlink(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.assets(root)
            with self.assertRaisesRegex(SystemExit, 'source'):
                CI.verify_assets(root, 'b' * 40)
            extra = root / 'unexpected'
            extra.write_text('extra')
            with self.assertRaisesRegex(SystemExit, 'Unexpected'):
                CI.verify_assets(root, COMMIT)
            extra.unlink()
            manifest = root / 'SHA256SUMS-arch'
            target = root / 'outside'
            target.write_bytes(manifest.read_bytes())
            manifest.unlink()
            manifest.symlink_to(target)
            with self.assertRaisesRegex(SystemExit, 'regular'):
                CI.verify_assets(root, COMMIT)

    def test_current_source_requires_one_request(self):
        with patch.object(CI, 'api', return_value={'object': {'sha': COMMIT}}) as api:
            CI.check_source_current(COMMIT)
            api.assert_called_once_with(f'repos/{CI.REPOSITORY}/git/ref/heads/master')

    def test_superseded_source(self):
        with patch.object(CI, 'api', return_value={'object': {'sha': 'b' * 40}}):
            with self.assertRaisesRegex(SystemExit, 'superseded'):
                CI.check_source_current(COMMIT)


if __name__ == '__main__':
    unittest.main()
