#!/usr/bin/env python3
"""Verify a same-repository Dependabot pull request without executing its code."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

REPOSITORY = 'Irrevia-Studios/irralloc'
REPOSITORY_ID = 1412599718
BOT_ID = 49699333
GITHUB_KEY = '968479A1AFF927E37D1A566BB5690EEEBB952194'
GITHUB_KEY_SHA256 = '6e8af687f60cf3f403151c8fb1b26e95e6f9e424ca60cc8f3787bd4466a3ef84'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def api(path, *, paginate=False):
    command = ['gh', 'api', '-H', 'Cache-Control: no-cache']
    if paginate:
        command.append('--paginate')
    result = subprocess.run([*command, path], check=True, capture_output=True, text=True)
    if not paginate:
        pull = json.loads(result.stdout)
        require(isinstance(pull, dict), 'Expected a GitHub pull request object')
        return pull

    # gh emits a separate JSON array per page without requiring --slurp.
    decoder = json.JSONDecoder()
    commits = []
    remaining = result.stdout.lstrip()
    while remaining:
        page, end = decoder.raw_decode(remaining)
        require(isinstance(page, list), 'Expected a GitHub commit list page')
        commits.extend(page)
        remaining = remaining[end:].lstrip()
    return commits


def bot(account):
    return (account is not None and account.get('login') == 'dependabot[bot]'
            and account.get('id') == BOT_ID and account.get('type') == 'Bot')


def validate_pull(pull):
    require(pull['state'] == 'open' and not pull['draft'], 'Require an open, ready pull request')
    require(bot(pull['user']), 'Pull request author must be the Dependabot bot account')
    require(pull['base']['ref'] == 'master', 'Pull request must target master')
    require(pull['head']['ref'].startswith('dependabot/'), 'Require a Dependabot head branch')
    for side in ('base', 'head'):
        repo = pull[side]['repo']
        require(repo is not None and repo['id'] == REPOSITORY_ID
                and repo['full_name'].casefold() == REPOSITORY.casefold()
                and repo['fork'] is False, 'Head and base must be the original repository, never a fork')
    return pull['head']['sha']


def validate_commit(commit):
    require(bot(commit.get('author')), 'Every commit author must map to the Dependabot bot account')
    require(commit.get('committer') is not None
            and commit['committer']['login'] == 'web-flow', 'Require the GitHub web-flow committer')
    verification = commit['commit']['verification']
    require(verification['verified'] is True and verification['reason'] == 'valid',
            'GitHub must report a valid signature for every commit')
    require(verification.get('signature') and verification.get('payload'),
            'Require the detached signature and signed payload')
    return verification


def github_signature(status):
    rejected = {'REVKEYSIG', 'EXPKEYSIG', 'EXPSIG', 'BADSIG', 'ERRSIG',
                'KEYREVOKED', 'KEYEXPIRED', 'SIGEXPIRED'}
    for line in status.splitlines():
        fields = line.split()
        if len(fields) >= 2 and fields[0] == '[GNUPG:]' and fields[1] in rejected:
            return False
    for line in status.splitlines():
        fields = line.split()
        if fields[:2] == ['[GNUPG:]', 'VALIDSIG']:
            values = fields[2:]
            if len(values) < 9:
                continue
            primary = values[9] if len(values) >= 10 else values[0]
            if primary == GITHUB_KEY:
                return True
    return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('number', type=int)
    args = parser.parse_args()
    require(args.number > 0, 'Require a positive pull request number')
    endpoint = f'repos/{REPOSITORY}/pulls/{args.number}'
    pull = api(endpoint)
    head = validate_pull(pull)
    commits = api(endpoint + '/commits?per_page=100', paginate=True)
    require(commits and len(commits) == pull['commits'] and commits[-1]['sha'] == head,
            'Commit list must be complete and match the reviewed head')
    verified = []
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        key = root / 'web-flow.asc'
        subprocess.run(['curl', '--fail', '--silent', '--show-error', '--location',
                        '--proto', '=https', '--proto-redir', '=https', '--max-time', '30',
                        'https://github.com/web-flow.gpg', '-o', str(key)], check=True)
        require(hashlib.sha256(key.read_bytes()).hexdigest() == GITHUB_KEY_SHA256,
                'GitHub web-flow key checksum mismatch')
        ring = root / 'trusted.gpg'
        subprocess.run(['gpg', '--homedir', str(root), '--batch', '--dearmor',
                        '--output', str(ring), str(key)], check=True, capture_output=True)
        for commit in commits:
            verification = validate_commit(commit)
            signature, payload = root / 'commit.asc', root / 'payload'
            signature.write_bytes(verification['signature'].encode())
            payload.write_bytes(verification['payload'].encode())
            result = subprocess.run(['gpg', '--homedir', str(root), '--batch',
                                     '--no-default-keyring', '--keyring', str(ring),
                                     '--status-fd', '1', '--verify', str(signature), str(payload)],
                                    check=True, capture_output=True, text=True)
            require(github_signature(result.stdout), 'Signature must use the pinned GitHub primary key')
            verified.append(commit['sha'])
    require(validate_pull(api(endpoint)) == head, 'Pull request head changed during verification')
    print(json.dumps(dict(repository=REPOSITORY, number=args.number, head=head,
                          commits=verified, github_key=GITHUB_KEY), indent=2))


if __name__ == '__main__':
    main()
