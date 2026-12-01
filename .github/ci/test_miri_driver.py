#!/usr/bin/env python3
"""Exercise Miri driver fail-fast scheduling without executing the interpreter."""
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location('miri_driver', ROOT / 'tests/miri_check.py')
DRIVER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DRIVER)
COMPLETION = (
    b'PASS real slab/type/sample/large/reference/mutex bookkeeping '
    b'under the interpreter-only OS model\n'
)


class Output(io.BytesIO):
    def read1(self, size):
        return self.read(size)


class Process:
    def __init__(self, data, code):
        self.stdout = Output(data)
        self.code = code

    def wait(self, timeout=None):
        return self.code

    def poll(self):
        return self.code


class MiriScheduling(unittest.TestCase):
    def exercise(self, accept_tree_race=False, *, seeds=1, corpus=None, error=None):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            toolchain = root / 'toolchain'
            (toolchain / 'bin').mkdir(parents=True)
            for name in ['rustc', 'cargo', 'miri', 'cargo-miri']:
                (toolchain / 'bin' / name).write_bytes(b'unit-test fixture, never executed')
            output = root / 'output'
            probes = []
            positives = []

            def check_output(command, **kwargs):
                if command[0] == 'git':
                    return b''
                if Path(command[0]).name == 'rustc':
                    return 'commit-hash: ' + DRIVER.NIGHTLY_COMMIT + '\n'
                return 'unit-test interpreter version\n'

            def popen(command, **kwargs):
                if 'setup' in command:
                    return Process(b'', 0)
                if 'checker-probes' in command:
                    mode = command[-1]
                    tree = '-Zmiri-tree-borrows ' in kwargs['env']['MIRIFLAGS'] + ' '
                    probes.append(('tree' if tree else 'stacked', mode))
                    if accept_tree_race and tree and mode == 'data-race':
                        return Process(b'', 0)
                    diagnostic = {'use-after-free': b'has been freed',
                                  'alias': b'Undefined Behavior', 'data-race': b'Data race'}[mode]
                    return Process(diagnostic + b'\n', 1)
                self.assertEqual(len(probes), 6, 'Positive execution preceded a canary')
                positives.append(command)
                if 'trace-smoke' in command:
                    return Process(COMPLETION, 0)
                return Process(COMPLETION * seeds if corpus is None else corpus, 0)

            argv = ['miri_check.py', '--toolchain', str(toolchain),
                    '--output', str(output), '--seeds', str(seeds)]
            with (patch.object(sys, 'argv', argv),
                  patch.object(DRIVER.subprocess, 'check_output', side_effect=check_output),
                  patch.object(DRIVER.subprocess, 'Popen', side_effect=popen),
                  patch('sys.stdout', new_callable=io.StringIO)):
                if error is not None:
                    with self.assertRaisesRegex(SystemExit, error):
                        DRIVER.main()
                elif accept_tree_race:
                    with self.assertRaises(SystemExit):
                        DRIVER.main()
                else:
                    DRIVER.main()
            report = json.loads((output / 'miri-results.json').read_text())
            self.assertEqual(len(probes), 6)
            return report, positives

    def test_accepted_canary_prevents_all_positive_execution(self):
        report, positives = self.exercise(accept_tree_race=True)
        self.assertFalse(report['complete'])
        self.assertFalse(report['commands'][-1]['passed'])
        self.assertEqual(positives, [])

    def test_both_models_keep_all_commands_after_successful_canaries(self):
        report, positives = self.exercise(accept_tree_race=False)
        self.assertTrue(report['complete'])
        self.assertEqual(len(report['commands']), 11)
        self.assertTrue(all(item['passed'] for item in report['commands']))
        self.assertEqual(len(positives), 4)
        self.assertEqual({item['model'] for item in report['profiles']}, {'stacked', 'tree'})

    def test_corpus_requires_one_completion_per_seed(self):
        for count in (0, 1, 3):
            with self.subTest(count=count):
                report, positives = self.exercise(
                    seeds=2, corpus=COMPLETION * count,
                    error=f'expected 2 positive completions, observed {count}',
                )
                self.assertFalse(report['complete'])
                self.assertFalse(report['commands'][-1]['passed'])
                self.assertEqual(len(positives), 2)

    def test_only_complete_lines_count_across_log_chunks(self):
        chunk_size = 65536
        marker = COMPLETION.rstrip(b'\n')
        diagnostic = (b'x' * chunk_size + marker
                      + b'x' * (chunk_size - len(marker)) + b'\n')
        padding = b'x' * (chunk_size - len(marker) // 2 - 2) + b'\n'
        report, _ = self.exercise(corpus=diagnostic + padding + COMPLETION)
        self.assertTrue(report['complete'])
        self.assertTrue(all(c['observed_positive_completion_lines'] == 1
                            for c in report['commands'] if c['label'].endswith('-bookkeeping')))


if __name__ == '__main__':
    unittest.main()
