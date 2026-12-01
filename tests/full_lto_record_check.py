#!/usr/bin/env python3
"""Reject interrupted conversions and stale completion records before export."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from validation import require
from full_lto import convert_archive


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True)
    parser.add_argument('--archive', help='Optional real completed Rust archive for conversion integration.')
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    checks = []

    def fail_extraction(command, **_kwargs):
        if command[:2] == ['llvm-ar', 't']:
            return subprocess.CompletedProcess(command, 0, 'fixture.bc\n', '')
        require(command[:2] == ['llvm-ar', 'x'], command)
        return subprocess.CompletedProcess(command, 1, '', 'fixture extraction failure')

    for stale in (False, True):
        with tempfile.TemporaryDirectory(dir=out) as selected:
            directory = Path(selected)
            archive = directory / 'input.a'
            archive.write_bytes(b'controlled interrupted-conversion fixture')
            report = directory / 'conversion.json'
            if stale:
                report.write_text('{"complete": true}\n')
            with (
                patch('full_lto.configure_tools'),
                patch('full_lto.command_tools', side_effect=lambda command, _env: [str(item) for item in command]),
                patch('full_lto.subprocess.run', side_effect=fail_extraction),
            ):
                try:
                    convert_archive(archive, directory, {})
                except SystemExit as error:
                    require(str(error) == 'fixture extraction failure', error)
                else:
                    raise AssertionError('Interrupted conversion returned success')
            progress = json.loads((directory / 'conversion-progress.json').read_text())
            require(not report.exists() and progress['complete'] is False, "Validation failed: not report.exists() and progress['complete'] is False")
            require(progress['commands'][-1]['returncode'] == 1, "Validation failed: progress['commands'][-1]['returncode'] == 1")
            checks.append(dict(label='stale restart' if stale else 'interrupted conversion', passed=True))

    with tempfile.TemporaryDirectory(dir=out) as selected:
        directory = Path(selected)
        archive = directory / 'input.a'
        archive.write_bytes(b'controlled timeout fixture')
        with (
            patch('full_lto.configure_tools'),
            patch('full_lto.command_tools', side_effect=lambda command, _env: [str(item) for item in command]),
            patch('full_lto.subprocess.run', side_effect=subprocess.TimeoutExpired(
                ['llvm-ar', 't'], 180, output=b'partial stdout', stderr=b'partial stderr')),
        ):
            try:
                convert_archive(archive, directory, {})
            except SystemExit as error:
                require('timed out' in str(error), "Validation failed: 'timed out' in str(error)")
            else:
                raise AssertionError('Timed out conversion returned success')
        progress = json.loads((directory / 'conversion-progress.json').read_text())
        command = progress['commands'][-1]
        require(command['returncode'] is None and command['timed_out'] is True, "Validation failed: command['returncode'] is None and command['timed_out'] is True")
        require(command['stdout'] == 'partial stdout' and command['stderr'] == 'partial stderr', "Validation failed: command['stdout'] == 'partial stdout' and command['stderr'] == 'partial stderr'")
        require(not (directory / 'conversion.json').exists(), "Validation failed: not (directory / 'conversion.json').exists()")
        checks.append(dict(label='conversion timeout retains partial command output', passed=True))

    if args.archive:
        archive = Path(args.archive).resolve()
        directory = out / 'real-conversion'
        converted = convert_archive(archive, directory, os.environ.copy())
        record = json.loads((directory / 'conversion.json').read_text())
        require(record['complete'] and record['members'], "Validation failed: record['complete'] and record['members']")
        require(record['output_sha256'] == hashlib.sha256(converted.read_bytes()).hexdigest(), "Validation failed: record['output_sha256'] == hashlib.sha256(converted.read_bytes()).hexdigest()")
        checks.append(dict(label='real archive conversion completed', passed=True,
                           input_sha256=record['input_sha256'], output_sha256=record['output_sha256'],
                           members=len(record['members'])))
    checks.append(dict(label='full-LTO completion record checks completed', passed=True))
    (out / 'full-lto-record-results.json').write_text(json.dumps(dict(complete=True,
        sources={name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest()
                 for name in ['full_lto.py', 'tests/full_lto_record_check.py']}, checks=checks), indent=2) + '\n')
    print(str(len(checks)) + ' full-LTO completion-record checks passed')


if __name__ == '__main__':
    main()
