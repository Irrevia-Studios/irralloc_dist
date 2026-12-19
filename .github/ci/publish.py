#!/usr/bin/env python3
"""Publish verified native package assets after the distro package matrix succeeds."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
from urllib.parse import quote

REPOSITORY = 'Irrevia-Studios/irralloc_dist'
DISTROS = {'arch', 'fedora', 'debian', 'ubuntu'}


def api(path):
    return json.loads(subprocess.check_output(
        ['gh', 'api', '-H', 'Cache-Control: no-cache', path], text=True))


def verify_assets(directory, commit):
    if any(p.is_symlink() or not p.is_file() for p in directory.iterdir()):
        raise SystemExit('Release assets must be regular files')
    manifests = sorted(directory.glob('provenance-*.json'))
    if len(manifests) != 4:
        raise SystemExit('Four package provenance records are required')
    seen, digests = set(), {}
    for manifest in manifests:
        manifest_bytes = manifest.read_bytes()
        record = json.loads(manifest_bytes)
        distro = record['distro']
        if (distro not in DISTROS or distro in seen or record['commit'] != commit or
                record['repository'] != REPOSITORY or record['installed_smoke_passed'] is not True):
            raise SystemExit('Package provenance does not match this tested source')
        name = record['package']
        suffix = '.pkg.tar.zst' if distro == 'arch' else '.rpm' if distro == 'fedora' else '.deb'
        if Path(name).name != name or not name.startswith('irralloc-' + distro + '-') or not name.endswith(suffix):
            raise SystemExit('Unexpected package filename')
        package = directory / name
        if package.is_symlink() or not package.is_file():
            raise SystemExit('Package must be a regular file')
        with package.open('rb') as stream:
            checksum = hashlib.file_digest(stream, 'sha256').hexdigest()
        if checksum != record['sha256']:
            raise SystemExit('Package checksum mismatch')
        sums = directory / ('SHA256SUMS-' + distro)
        sum_bytes = (checksum + '  ' + name + '\n').encode()
        if sums.read_bytes() != sum_bytes:
            raise SystemExit('Checksum manifest mismatch')
        seen.add(distro)
        digests[manifest.name] = 'sha256:' + hashlib.sha256(manifest_bytes).hexdigest()
        digests[sums.name] = 'sha256:' + hashlib.sha256(sum_bytes).hexdigest()
        digests[name] = 'sha256:' + checksum
    if seen != DISTROS or {p.name for p in directory.iterdir()} != digests.keys():
        raise SystemExit('Unexpected or missing release assets')
    return digests


def check_source_current(commit):
    if api(f'repos/{REPOSITORY}/git/ref/heads/master')['object']['sha'] != commit:
        raise SystemExit('A newer master commit superseded this release')


def publish_draft(release_id, commit, expected):
    endpoint = f'repos/{REPOSITORY}/releases/{release_id}'
    uploaded = api(endpoint + '/assets?per_page=100')
    if len(uploaded) != len(expected) or {a['name'] for a in uploaded} != expected.keys():
        raise SystemExit('Incomplete upload; release remains a draft')
    for asset in uploaded:
        if asset.get('state') != 'uploaded' or asset.get('digest') != expected[asset['name']]:
            raise SystemExit('Uploaded asset state or digest differs; release remains a draft')
    check_source_current(commit)
    subprocess.run(['gh', 'api', '--method', 'PATCH', endpoint, '-F', 'draft=false'], check=True)


def main():
    if (os.environ.get('GITHUB_REPOSITORY') != REPOSITORY or
            os.environ.get('GITHUB_EVENT_NAME') != 'push' or
            os.environ.get('GITHUB_REF') != 'refs/heads/master'):
        raise SystemExit('Release publishing requires the distribution repository master push')
    commit = os.environ['GITHUB_SHA']
    directory = Path('release-assets').resolve()
    digests = verify_assets(directory, commit)
    assets = [str(directory / name) for name in sorted(digests)]
    check_source_current(commit)
    version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
    tag = 'v' + version
    tag_ref = 'refs/tags/' + tag
    subprocess.run(['git', 'check-ref-format', tag_ref], check=True)
    message = subprocess.check_output(['git', 'show', '-s', '--format=%B', commit], text=True)
    subject, separator, trailer = message.rstrip('\n').partition('\n\n')
    author = subprocess.check_output(['git', 'show', '-s', '--format=%an <%ae>', commit], text=True)
    if subject != tag or not separator or trailer != 'Signed-off-by: ' + author.rstrip('\n'):
        raise SystemExit('The public commit must use the release version and author sign-off')
    refs = api(f'repos/{REPOSITORY}/git/matching-refs/tags/{quote(tag, safe="")}')
    if any(ref['ref'] == tag_ref for ref in refs):
        raise SystemExit('The release tag already exists')
    body = dict(tag_name=tag, target_commitish=commit, name=tag,
                body='Native packages built and installation-tested in Arch Linux, Fedora, Debian and Ubuntu. '
                     'SHA-256 manifests and source provenance accompany the unsigned packages.',
                draft=True, prerelease=False, make_latest='false')
    with tempfile.TemporaryDirectory() as temporary:
        payload = Path(temporary) / 'release.json'
        payload.write_text(json.dumps(body))
        release = json.loads(subprocess.check_output([
            'gh', 'api', '--method', 'POST', f'repos/{REPOSITORY}/releases', '--input', str(payload)], text=True))
        subprocess.run(['gh', 'release', 'upload', tag, '--repo', REPOSITORY, *assets], check=True)
        publish_draft(release['id'], commit, digests)


if __name__ == '__main__':
    main()
