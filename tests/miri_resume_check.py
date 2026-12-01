#!/usr/bin/env python3
"""Check that Miri continuation cannot reuse stale, partial or damaged evidence."""
import copy
import gzip
import json
from pathlib import Path
import tempfile
import unittest

from miri_check import file_sha, resume_report


class ResumeChecks(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.out = Path(self.directory.name)
        fields = ['format', 'date', 'configuration', 'scope', 'toolchain', 'checking_flags',
                  'requested_logging', 'requested_corpus_logging', 'base_environment',
                  'input_hashes', 'rustc', 'miri', 'toolchain_hashes', 'full_traces']
        self.expected = {field: field for field in fields}
        self.expected['checking_flags'] = ['-Zmiri-strict-provenance']
        self.expected['requested_seeds'] = 64
        self.report = dict(self.expected, complete=True,
            profiles=[dict(model='stacked', seeds=64, passed=True,
                           flags=['-Zmiri-strict-provenance', '-Zmiri-many-seeds=0..64',
                                  '-Zmiri-many-seeds-keep-going'])], commands=[])
        for kind in ['setup', 'use-after-free', 'alias', 'data-race', 'trace-smoke', 'bookkeeping']:
            label = kind if kind == 'setup' else 'stacked-' + kind
            invalid = kind in ['use-after-free', 'alias', 'data-race']
            diagnostic = 'deliberate checker diagnostic' if invalid else None
            log = self.out / (label + '.log.gz')
            log.write_bytes(gzip.compress((diagnostic or 'positive completion').encode()))
            self.report['commands'].append(dict(label=label, log=str(log), passed=True,
                returncode=1 if invalid else 0, expected_diagnostic=diagnostic,
                retained_log_sha256=file_sha(log), observed_positive_completion_lines={
                    'bookkeeping': 64, 'trace-smoke': 1}.get(kind, 0)))
        self.save(self.report)

    def save(self, report):
        (self.out / 'miri-results.json').write_text(json.dumps(report))

    def test_complete_result_and_interrupted_continuation(self):
        self.assertEqual(resume_report(self.out, self.expected), self.report)
        # A later partial invocation cannot replace the completed checkpoint.
        self.save(dict(self.report, complete=False, commands=[]))
        self.assertEqual(resume_report(self.out, self.expected), self.report)
        (self.out / 'miri-results.json').write_text('{interrupted JSON')
        self.assertEqual(resume_report(self.out, self.expected), self.report)

    def test_changed_inputs_options_and_toolchain(self):
        for field in self.expected:
            with self.subTest(field=field):
                changed = dict(self.expected, **{field: 'changed'})
                with self.assertRaises(SystemExit):
                    resume_report(self.out, changed)

    def test_corrupted_log(self):
        log = Path(self.report['commands'][-1]['log'])
        log.write_bytes(gzip.compress(b'changed'))
        with self.assertRaises(SystemExit):
            resume_report(self.out, self.expected)

    def test_partial_seed_corpus(self):
        self.report['commands'][-1]['observed_positive_completion_lines'] = 63
        self.save(self.report)
        with self.assertRaises(SystemExit):
            resume_report(self.out, self.expected)

    def test_incomplete_positive_trace(self):
        trace = next(c for c in self.report['commands'] if c['label'] == 'stacked-trace-smoke')
        trace['observed_positive_completion_lines'] = 0
        self.save(self.report)
        with self.assertRaisesRegex(SystemExit, 'incomplete Miri completion counts'):
            resume_report(self.out, self.expected)

    def test_changed_profile_flags(self):
        self.report['profiles'][0]['flags'] = ['-Zmiri-disable-validation']
        self.save(self.report)
        with self.assertRaises(SystemExit):
            resume_report(self.out, self.expected)

    def test_missing_and_duplicate_commands(self):
        for commands in [self.report['commands'][:-1], self.report['commands'] + self.report['commands'][:1]]:
            self.save(dict(self.report, commands=commands))
            with self.assertRaises(SystemExit):
                resume_report(self.out, self.expected)

    def test_unconfirmed_checker_diagnostic(self):
        report = copy.deepcopy(self.report)
        report['commands'][1]['expected_diagnostic'] = 'absent diagnostic'
        self.save(report)
        with self.assertRaises(SystemExit):
            resume_report(self.out, self.expected)


if __name__ == '__main__':
    unittest.main()
