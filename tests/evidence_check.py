#!/usr/bin/env python3
"""Check completed native reports and reject missing, failed or truncated checks."""
import argparse
import copy
import hashlib
import json
from pathlib import Path

from record_verification import REPORTS, completed_matrix, verified_checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--native')
    parser.add_argument('--libcxx')
    parser.add_argument('--no-cxx')
    parser.add_argument('--profile', action='append', default=[],
                        help='Additional completed profile directory; may be repeated.')
    parser.add_argument('--rust-cfi', action='append', default=[],
                        help='Completed independent Rust CFI report; may be repeated.')
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    if not any((args.native, args.libcxx, args.no_cxx, args.profile, args.rust_cfi)):
        parser.error('Select a native matrix/profile or a Rust CFI report')
    directories = []
    for selected in [args.native, args.libcxx]:
        if selected is None:
            continue
        base = Path(selected).resolve()
        matrix = completed_matrix(base)
        directories.extend(base / profile['name'] for profile in matrix['profiles'])
    if args.no_cxx:
        directories.append(Path(args.no_cxx).resolve())
    directories.extend(Path(selected).resolve() for selected in args.profile)
    directories = list(dict.fromkeys(directories))
    records = []
    rust_cfi = []

    def reject(filename, content, configuration, label):
        try:
            verified_checks(filename, content, configuration)
        except SystemExit as error:
            return dict(case=label, rejected=True, reason=str(error))
        raise SystemExit('Exporter accepted ' + label + ': ' + filename)

    def inspect(path, content, configuration, require_complete=False):
        filename = path.name
        checks = verified_checks(filename, content, configuration)
        truncated = copy.deepcopy(content)
        truncated['checks'] = checks[:-1]
        failed = copy.deepcopy(content)
        failed['checks'][0]['passed'] = False
        missing = copy.deepcopy(content)
        del missing['checks']
        cases = [('truncated', truncated), ('failed', failed), ('missing', missing)]
        if require_complete:
            incomplete = copy.deepcopy(content)
            incomplete['complete'] = False
            cases.append(('incomplete', incomplete))
        return dict(path=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                    complete_report_accepted=True, check_count=len(checks),
                    negative_cases=[reject(filename, altered, configuration, label)
                                    for label, altered in cases])

    for directory in directories:
        configuration = json.loads((directory / 'configuration.json').read_text())
        found = 0
        for filename in REPORTS:
            path = directory / filename
            if not path.is_file() or not filename.endswith('results.json') or filename == 'build-results.json':
                continue
            content = json.loads(path.read_text())
            records.append(inspect(path, content, configuration,
                                   require_complete=filename == 'gvisor-results.json'))
            found += 1
        if not found:
            raise SystemExit('No completed verification reports: ' + str(directory))
    for selected in args.rust_cfi:
        path = Path(selected).resolve()
        if path.name != 'rust-cfi-results.json':
            raise SystemExit('Expected rust-cfi-results.json: ' + str(path))
        content = json.loads(path.read_text())
        rust_cfi.append(inspect(path, content, content['configuration'], require_complete=True))
    output = Path(args.output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    sources = [Path(__file__).resolve(), Path(__file__).with_name('record_verification.py').resolve()]
    output.write_text(json.dumps(dict(profiles=len(directories), reports=records, rust_cfi_reports=rust_cfi,
        sources={path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in sources}), indent=2) + '\n')
    negative_count = sum(len(record['negative_cases']) for record in records)
    print(f'{len(records)} completed reports accepted; {negative_count} invalid variants rejected')
    if rust_cfi:
        print(f'{len(rust_cfi)} Rust CFI reports accepted; {len(rust_cfi) * 4} invalid variants rejected')


if __name__ == '__main__':
    main()
