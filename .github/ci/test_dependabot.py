#!/usr/bin/env python3
"""Reject forged bot identities, external branches and untrusted signers."""
import copy
import importlib.util
from pathlib import Path
from subprocess import CompletedProcess
import sys
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('dependabot_guard', Path(__file__).with_name('verify_dependabot.py'))
GUARD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GUARD)


def account():
    return dict(login='dependabot[bot]', id=GUARD.BOT_ID, type='Bot')


def pull():
    repo = dict(id=GUARD.REPOSITORY_ID, full_name=GUARD.REPOSITORY, fork=False)
    return dict(state='open', draft=False, user=account(),
                base=dict(ref='master', repo=copy.deepcopy(repo)),
                head=dict(ref='dependabot/github_actions/update', sha='a' * 40,
                          repo=copy.deepcopy(repo)))


def commit():
    return dict(author=account(), committer=dict(login='web-flow'),
                commit=dict(verification=dict(verified=True, reason='valid',
                                              signature='signature', payload='payload')))


class DependabotGuard(unittest.TestCase):
    def test_api_reads_concatenated_commit_pages(self):
        output = CompletedProcess([], 0, ' [\n{"sha":"first"}]\n[{"sha":"second"}]  ')
        with patch.object(GUARD.subprocess, 'run', return_value=output) as run:
            self.assertEqual(GUARD.api('pulls/1/commits', paginate=True),
                             [{'sha': 'first'}, {'sha': 'second'}])
        run.assert_called_once_with(['gh', 'api', '-H', 'Cache-Control: no-cache',
                                     '--paginate', 'pulls/1/commits'],
                                    check=True, capture_output=True, text=True)

    def test_non_array_commit_page_is_rejected(self):
        with (patch.object(GUARD.subprocess, 'run', return_value=CompletedProcess([], 0, '{}')),
              self.assertRaisesRegex(ValueError, 'Expected a GitHub commit list page')):
            GUARD.api('pulls/1/commits', paginate=True)

    def test_key_checksum_mismatch_stops_before_gpg(self):
        def download(command, *, check):
            self.assertEqual(command[0], 'curl')
            self.assertTrue(check)
            Path(command[-1]).write_bytes(b'unexpected public key')

        proposal = dict(pull(), commits=1)
        commits = [dict(commit(), sha=proposal['head']['sha'])]
        with (patch.object(sys, 'argv', ['verify_dependabot.py', '1']),
              patch.object(GUARD, 'api', side_effect=[proposal, commits]),
              patch.object(GUARD.subprocess, 'run', side_effect=download) as run,
              self.assertRaisesRegex(ValueError, 'GitHub web-flow key checksum mismatch')):
            GUARD.main()
        self.assertEqual(run.call_count, 1)

    def test_same_repository_bot_pull(self):
        self.assertEqual(GUARD.validate_pull(pull()), 'a' * 40)

    def test_impostor_pull_authors(self):
        for field, value in [('login', 'human'), ('id', 1), ('type', 'User')]:
            data = pull()
            data['user'][field] = value
            with self.assertRaises(ValueError):
                GUARD.validate_pull(data)

    def test_external_or_fork_repository(self):
        for side in ['head', 'base']:
            for field, value in [('id', 1), ('full_name', 'other/irralloc'), ('fork', True)]:
                data = pull()
                data[side]['repo'][field] = value
                with self.assertRaises(ValueError):
                    GUARD.validate_pull(data)
        data = pull()
        data['head']['repo'] = None
        with self.assertRaises(ValueError):
            GUARD.validate_pull(data)

    def test_wrong_branch_or_nonready_pull(self):
        for field, value in [('state', 'closed'), ('draft', True)]:
            data = pull()
            data[field] = value
            with self.assertRaises(ValueError):
                GUARD.validate_pull(data)
        data = pull()
        data['base']['ref'] = 'other'
        with self.assertRaises(ValueError):
            GUARD.validate_pull(data)

    def test_commit_identity_and_verification(self):
        self.assertTrue(GUARD.validate_commit(commit()))
        for field, value in [('login', 'human'), ('id', 1), ('type', 'User')]:
            data = commit()
            data['author'][field] = value
            with self.assertRaises(ValueError):
                GUARD.validate_commit(data)
        for field, value in [('verified', False), ('reason', 'unknown_key'),
                             ('signature', None), ('payload', None)]:
            data = commit()
            data['commit']['verification'][field] = value
            with self.assertRaises(ValueError):
                GUARD.validate_commit(data)
        data = commit()
        data['committer']['login'] = 'human'
        with self.assertRaises(ValueError):
            GUARD.validate_commit(data)

    def test_pinned_primary_key_and_subkeys(self):
        fields = '2026-11-13 12345 0 4 0 1 10 00'
        self.assertTrue(GUARD.github_signature(f'[GNUPG:] VALIDSIG {GUARD.GITHUB_KEY} {fields}'))
        self.assertTrue(GUARD.github_signature(f'[GNUPG:] VALIDSIG {"A" * 40} {fields} {GUARD.GITHUB_KEY}'))
        self.assertFalse(GUARD.github_signature(f'[GNUPG:] VALIDSIG {"A" * 40} {fields}'))
        self.assertFalse(GUARD.github_signature('[GNUPG:] GOODSIG B5690EEEBB952194 GitHub'))
        self.assertFalse(GUARD.github_signature('[GNUPG:] VALIDSIG'))
        for rejection in ['KEYREVOKED', 'KEYEXPIRED', 'SIGEXPIRED', 'REVKEYSIG']:
            self.assertFalse(GUARD.github_signature(
                f'[GNUPG:] {rejection}\n[GNUPG:] VALIDSIG {GUARD.GITHUB_KEY} {fields}'))


if __name__ == '__main__':
    unittest.main()
