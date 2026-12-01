#!/usr/bin/env python3
"""Require incomplete, diagnostic reports when lint or package commands time out."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


LINT = load('lint_driver', 'tests/lint_check.py')
SMOKE = load('smoke_driver', 'packaging/smoke.py')


class DriverTimeouts(unittest.TestCase):
    def timeout(self):
        return subprocess.TimeoutExpired(['controlled'], 1, output=b'partial\n', stderr=b'bad: \xff\n')

    def check_record(self, report, commands):
        self.assertFalse(report['complete'])
        self.assertTrue(commands[-1]['timed_out'])
        self.assertIsNone(commands[-1]['returncode'])
        self.assertEqual(commands[-1]['stdout'], 'partial\n')
        self.assertEqual(commands[-1]['stderr'], 'bad: \ufffd\n')

    def test_first_lint_timeout_has_a_failed_report(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)
            with (patch.object(sys, 'argv', ['lint_check.py', '--output', str(output)]),
                  patch.object(LINT, 'configure_tools'), patch.object(LINT, 'host_rust_flags', return_value=[]),
                  patch.object(LINT, 'command_tools', side_effect=lambda command, _env: list(map(str, command))),
                  patch.object(LINT.subprocess, 'run', side_effect=self.timeout()),
                  self.assertRaisesRegex(SystemExit, 'Lint command timed out')):
                LINT.main()
            report = json.loads((output / 'lint-results.json').read_text())
            self.check_record(report, report['checks'])
            self.assertFalse(report['checks'][-1]['passed'])

    def test_first_package_timeout_has_a_failed_report(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            library = root / 'usr/lib/libirralloc.so'
            library.parent.mkdir(parents=True)
            library.write_bytes(b'controlled library')
            header = root / 'usr/include/irralloc.h'
            header.parent.mkdir(parents=True)
            header.write_bytes((ROOT / 'include/irralloc.h').read_bytes())
            notices = root / 'notices'
            notices.mkdir()
            (notices / 'installed-notices.json').write_text(json.dumps(dict(
                files=[], components=[], system_license_provider='controlled')))
            output = root / 'results'
            with (patch.object(sys, 'argv', ['smoke.py', '--library', str(library),
                    '--licensedir', str(notices), '--root', str(root), '--output', str(output)]),
                  patch.object(SMOKE.subprocess, 'run', side_effect=self.timeout()),
                  self.assertRaisesRegex(SystemExit, 'Package smoke command timed out')):
                SMOKE.main()
            report = json.loads((output / 'summary.json').read_text())
            self.check_record(report, report['commands'])
            self.assertGreaterEqual(report['seconds'], 0)


if __name__ == '__main__':
    unittest.main()
