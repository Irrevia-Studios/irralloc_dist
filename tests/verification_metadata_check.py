#!/usr/bin/env python3
"""Keep optional host observations distinct from required export commands."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
from unittest.mock import patch

import record_verification as exporter
from validation import require

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    checks = []
    prefix = 'GNU_STACK 0x0 0x0 0x0 0x0 0x0 '
    for permissions, expected in [('RW', True), ('R', True), ('RWE', False),
                                  ('R E', False), ('RW E', False)]:
        require(exporter.nonexecutable_stack(prefix + permissions + ' 0x10') is expected,
                'Incorrect executable-stack classification: ' + permissions)
    for listing in ['', prefix + 'RW', (prefix + 'RW 0x10\n') * 2]:
        require(not exporter.nonexecutable_stack(listing),
                'Missing, incomplete or duplicate stack headers accepted')
    checks.append(dict(label='stack permissions include split executable flag tokens', passed=True))
    filename = 'reference-results.json'
    profile = dict(configuration={}, binary_sha256='current',
                   checks=[dict(label='reference state rejects retired-zero', passed=True)])
    require(exporter.verified_profile_checks(filename, profile, {}, 'current') == profile['checks'],
            'Matching verification report was rejected')
    for report in [{**profile, 'binary_sha256': 'previous'},
                   {**profile, 'configuration': {'CONFIG_NATIVE': 'false'}},
                   {'configuration': profile['configuration'], 'checks': profile['checks']}]:
        try:
            exporter.verified_profile_checks(filename, report, {}, 'current')
        except SystemExit:
            pass
        else:
            raise AssertionError('Verification report for a different or unknown build was accepted')
    checks.append(dict(label='live verification reports require matching library and configuration', passed=True))
    arguments = ['metadata-fixture', '-J']
    failure = subprocess.CompletedProcess(arguments, 1, 'partial output', 'CPU sysfs unavailable')
    success = subprocess.CompletedProcess(arguments, 0, 'complete output', '')

    with patch.object(exporter, 'command_tools', side_effect=lambda args, _env: args):
        with patch.object(exporter.subprocess, 'run', return_value=failure):
            record = exporter.command(arguments, required=False)
            require(record == dict(command=arguments, returncode=1,
                                  stdout='partial output', stderr='CPU sysfs unavailable'), "Validation failed: record == dict(command=arguments, returncode=1,\n                                  stdout='partial output', stderr='CPU sysfs unavailable')")
            checks.append(dict(label='optional failure retains command, status and output', passed=True))
            try:
                exporter.command(arguments)
            except SystemExit as error:
                require(str(error) == 'partial outputCPU sysfs unavailable', "Validation failed: str(error) == 'partial outputCPU sysfs unavailable'")
            else:
                raise AssertionError('Required command failure was accepted')
            checks.append(dict(label='required nonzero exit remains fatal', passed=True))
        with patch.object(exporter.subprocess, 'run', return_value=success):
            record = exporter.command(arguments)
            require(record == dict(command=arguments, returncode=0,
                                  stdout='complete output', stderr=''), "Validation failed: record == dict(command=arguments, returncode=0,\n                                  stdout='complete output', stderr='')")
            checks.append(dict(label='required success retains its observation', passed=True))
        with patch.object(exporter.subprocess, 'run', side_effect=FileNotFoundError('missing metadata tool')):
            record = exporter.command(arguments, required=False)
            require(record == dict(command=arguments, returncode=None,
                                  stdout='', stderr='missing metadata tool'), "Validation failed: record == dict(command=arguments, returncode=None,\n                                  stdout='', stderr='missing metadata tool')")
            checks.append(dict(label='optional missing tool is recorded without success', passed=True))
            try:
                exporter.command(arguments)
            except FileNotFoundError:
                pass
            else:
                raise AssertionError('Required missing tool was accepted')
            checks.append(dict(label='required missing tool remains fatal', passed=True))

    checks.append(dict(label='verification metadata checks completed', passed=True))
    (out / 'metadata-results.json').write_text(json.dumps(dict(complete=True,
        sources={name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest()
                 for name in ['tests/record_verification.py', 'tests/verification_metadata_check.py']},
        checks=checks), indent=2) + '\n')
    print(str(len(checks)) + ' verification metadata checks passed')


if __name__ == '__main__':
    main()
