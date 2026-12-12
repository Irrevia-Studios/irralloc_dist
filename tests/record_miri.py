#!/usr/bin/env python3
"""Export completed Miri runs, signed tooling provenance and frozen source hashes."""
import argparse
import gzip
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
import tarfile
from miri_check import NIGHTLY, NIGHTLY_COMMIT, NIGHTLY_MANIFEST_SIGNATURE_SHA256

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from dependency_policy import versions
from signature_policy import verified_primary
RELEASE_KEY = '108F66205EAEB0AAA8DD5E1C85AB96E6FA1BE5FE'


def release_signature_matches(status):
    """Accept a validated release primary key or one of its signing subkeys."""
    return verified_primary(status, RELEASE_KEY)


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1048576), b''):
            digest.update(chunk)
    return digest.hexdigest()


def command(args, env=None):
    args = list(map(str, args))
    result = subprocess.run(args, cwd=ROOT, env=env, capture_output=True, text=True, timeout=60)
    require(result.returncode == 0, result.stdout + result.stderr)
    return dict(command=args, returncode=result.returncode, stdout=result.stdout, stderr=result.stderr)


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--input', required=True, help='Completed tests/miri_check.py output directory')
    parser.add_argument('--native-checkpoint', required=True, help='Previously pushed native evidence commit')
    parser.add_argument('--native-manifest', default='verification/source-manifest.json',
                        help='Source manifest path inside that native checkpoint')
    parser.add_argument('--release-manifest', required=True)
    parser.add_argument('--release-signature', required=True)
    parser.add_argument('--component-archives', required=True, help='Locally cached signed-distribution component archives')
    parser.add_argument('--fixture-checks', required=True, help='Executed maximum-Clippy check record')
    parser.add_argument('--output', default=str(ROOT / 'verification/miri'))
    args = parser.parse_args()
    source = Path(args.input).resolve()
    report = json.loads((source / 'miri-results.json').read_text())
    require(report.get('complete'), 'Interrupted or incomplete Miri run')
    require(report.get('input_hashes') and all(sha(ROOT / item['path']) == item['sha256']
            for item in report['input_hashes']), 'Executed Miri inputs changed before export')
    fixture_path = Path(args.fixture_checks).resolve()
    fixture = json.loads(fixture_path.read_text())
    fixture_log = fixture_path.parent / fixture['log']
    require(fixture['returncode'] == 0 and sha(fixture_log) == fixture['log_sha256'] and
            all(sha(ROOT / item['path']) == item['sha256'] for item in fixture['inputs']),
            'Missing/stale/failed fixture lint evidence')
    report['fixture_checks'] = fixture
    require({p['model'] for p in report['profiles']} == {'stacked', 'tree'} and
            len(report['profiles']) == 2 and all(p['passed'] for p in report['profiles']),
            'Both completed, passing borrow models are required')
    require(len(report['commands']) == 11 and all(c['passed'] for c in report['commands']),
            'Require setup and both models with three rejected canaries, trace smoke and corpus')
    expected = {'setup'}
    for model in ['stacked', 'tree']:
        expected.update(model + '-' + kind for kind in
                        ['use-after-free', 'alias', 'data-race', 'trace-smoke', 'bookkeeping'])
    require({c['label'] for c in report['commands']} == expected, 'Unexpected/missing Miri command')
    for model in ['stacked', 'tree']:
        profile = next(p for p in report['profiles'] if p['model'] == model)
        require(profile['seeds'] == report['requested_seeds'] and
                f'-Zmiri-many-seeds=0..{profile["seeds"]}' in profile['flags'], 'Seed range mismatch')
        corpus = next(c for c in report['commands'] if c['label'] == model + '-bookkeeping')
        require(corpus['observed_positive_completion_lines'] == profile['seeds'],
                'Missing per-seed positive completions: ' + model)
        trace = next(c for c in report['commands'] if c['label'] == model + '-trace-smoke')
        require(trace['observed_positive_completion_lines'] == 1,
                'Expected exactly one positive trace completion: ' + model)
    for item in report['commands']:
        log = Path(item['log'])
        require(item.get('retained_log_sha256') == sha(log),
                'Miri diagnostic log changed before export: ' + item['label'])
        with gzip.open(log, 'rt', errors='replace') as stream:
            retained = stream.read()
        if item['expected_diagnostic'] is not None:
            require(item['returncode'] != 0 and item['expected_diagnostic'].lower() in retained.lower(),
                    'Expected UB was not independently confirmed: ' + item['label'])
        else:
            require(item['returncode'] == 0, 'Positive Miri run failed: ' + item['label'])
        item['retained_log_sha256'] = sha(log)
        item['exported_log'] = log.name

    checkpoint = command(['git', 'rev-parse', args.native_checkpoint])['stdout'].strip()
    native = json.loads(command(['git', 'show', checkpoint + ':' + args.native_manifest])['stdout'])
    runtime = [f for f in native['files'] if f['path'].startswith(('src/', 'native/', 'include/', 'vendor/', 'rust/'))
               or f['path'] in ['Cargo.toml', 'Cargo.lock', 'build.py', 'build.rs', 'hardening.py',
                               'core_sysroot.py', 'rustc_policy.py', 'rust_lint_policy.py',
                               'toolchain.py', 'elf_layout.py', '.cargo/config.toml']]
    require(runtime and all(sha(ROOT / f['path']) == f['sha256'] for f in runtime),
            'Native runtime/vendor/build inputs changed; refresh native evidence first')
    report['native_checkpoint'] = dict(commit=checkpoint, manifest=args.native_manifest,
                                       unchanged_runtime_vendor_build_files=len(runtime))

    release_manifest = Path(args.release_manifest).resolve()
    release_signature = Path(args.release_signature).resolve()
    signature_sha256 = sha(release_signature)
    require(signature_sha256 == NIGHTLY_MANIFEST_SIGNATURE_SHA256, 'Nightly release signature checksum mismatch')
    signature = command(['gpg', '--batch', '--status-fd', '1', '--verify', release_signature, release_manifest])
    require(release_signature_matches(signature['stdout']), 'Wrong release signer')
    manifest = tomllib.loads(release_manifest.read_text())
    require(manifest['date'] == report['date'] == NIGHTLY, 'Signed distribution date mismatch')
    toolchain = Path(report['toolchain'])
    tool_env = dict(os.environ, PATH=str(toolchain / 'bin') + os.pathsep + os.environ.get('PATH', ''))
    rustc = command([toolchain / 'bin/rustc', '-Vv'])
    require(NIGHTLY_COMMIT in rustc['stdout'] and rustc['stdout'] == report['rustc'], 'Interpreter compiler mismatch')
    tooling = dict(date=manifest['date'], release_key_fingerprint=RELEASE_KEY,
                   manifest_sha256=sha(release_manifest), signature_sha256=signature_sha256,
                   signature_check=signature, rustc=rustc,
                   cargo=command([toolchain / 'bin/cargo', '--version']),
                   miri=command([toolchain / 'bin/cargo', 'miri', '--version'], tool_env),
                   components=[], installed_binaries=[])
    require(tooling['miri']['stdout'] == report['miri'], 'Miri binary version mismatch')
    for name in ['rustc', 'cargo', 'rust-std', 'rust-src', 'miri-preview']:
        package = manifest['pkg'][name]
        target = package['target']['*' if name == 'rust-src' else 'x86_64-unknown-linux-gnu']
        archive = Path(args.component_archives).resolve() / target['xz_url'].rsplit('/', 1)[-1]
        digest = sha(archive)
        require(digest == target['xz_hash'], 'Component archive checksum mismatch: ' + name)
        if name == 'miri-preview':
            member = archive.name.removesuffix('.tar.xz') + '/README.md'
            with tarfile.open(archive, 'r:xz') as stream:
                readme = stream.extractfile(member).read()
                license_root = archive.name.removesuffix('.tar.xz') + '/miri-preview/share/doc/miri/'
                notices = {name: stream.extractfile(license_root + name).read()
                           for name in ['LICENSE-MIT', 'LICENSE-APACHE']}
            tooling['documentation_source'] = dict(
                repository='https://github.com/rust-lang/miri.git',
                distribution_git_commit=package['git_commit_hash'],
                source='README bundled in the checksum-verified signed Miri component',
                archive_sha256=digest, member=member,
                readme_sha256=hashlib.sha256(readme).hexdigest(),
                licenses=[dict(path='MIRI_' + name, archive_member=license_root + name,
                               sha256=hashlib.sha256(data).hexdigest())
                          for name, data in notices.items()])
        tooling['components'].append(dict(name=name, version=package['version'],
                                          distribution_git_commit=package['git_commit_hash'],
                                          archive_url=target['xz_url'], archive_sha256=target['xz_hash'],
                                          verified_local_sha256=digest, archive_bytes=archive.stat().st_size))
    for name in ['rustc', 'cargo', 'miri', 'cargo-miri', 'rustdoc']:
        path = toolchain / 'bin' / name
        tooling['installed_binaries'].append(dict(path=str(path), bytes=path.stat().st_size, sha256=sha(path)))
    tooling['archive_verification'] = 'Each component archive was SHA-256 checked against this signed manifest before installation and again during export; cached archives are not included in committed evidence.'
    tooling['std_dependency_scope'] = 'Sysroot tooling uses the matching signed rust-src/library/vendor directory, outside the allocator subtree graph.'

    env = {k: v for k, v in os.environ.items() if not k.startswith('CONFIG_') and
           k not in ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER',
                     'RUSTC_WORKSPACE_WRAPPER', 'LD_PRELOAD']}
    graphs = []
    for name in ['Cargo.toml', 'tests/primitives/Cargo.toml', 'tests/miri/Cargo.toml']:
        evidence = command(['cargo', 'metadata', '--frozen', '--format-version', '1',
                            '--manifest-path', ROOT / name], env)
        metadata = json.loads(evidence.pop('stdout'))
        members = set(metadata['workspace_members'])
        crates = [p for p in metadata['packages'] if p['id'] not in members]
        require({p['name']: p['version'] for p in crates} == versions() and len(crates) == len(versions()) and
                all(p['source'] is None and Path(p['manifest_path']).is_relative_to(ROOT / 'vendor') for p in crates),
                'Dependency graph differs from the frozen local provenance ledger: ' + name)
        graphs.append(dict(manifest=name, crates=[dict(name=p['name'], version=p['version'],
                          path=str(Path(p['manifest_path']).relative_to(ROOT))) for p in crates], **evidence))
    report['dependency_graphs'] = graphs

    tracked = command(['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard'])['stdout'].split('\0')
    files = []
    for name in sorted(set(tracked)):
        if not name or name.startswith(('verification/', 'docs/')) or name in [
                'AGENTS.md', 'README.md', 'third_party.md', 'LICENSE', 'vendor/PATCHES.md']:
            continue
        path = ROOT / name
        files.append(dict(path=name, bytes=path.stat().st_size, sha256=sha(path)))
    inputs = dict(format=1, date=report['finished_utc'].split('T')[0], files=files,
                  distribution_date=report['date'],
                  scope='Final source/fixture snapshot; native input hashes separately match the previously pushed checkpoint.')
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    for item in report['commands']:
        shutil.copyfile(Path(item['log']), out / item['exported_log'])
    shutil.copyfile(fixture_log, out / 'miri-fixture-clippy.log')
    shutil.copyfile(release_signature, out / 'nightly-manifest.toml.asc')
    (out / 'rust-release-key.asc').write_text(command(['gpg', '--batch', '--armor', '--export', RELEASE_KEY])['stdout'])
    (out / 'nightly-manifest.toml.gz').write_bytes(gzip.compress(release_manifest.read_bytes(), mtime=0))
    (out / 'MIRI_README.md').write_bytes(readme)
    for name, data in notices.items():
        (out / ('MIRI_' + name)).write_bytes(data)
    save(out / 'source-manifest.json', inputs)
    save(out / 'tooling.json', tooling)
    save(out / 'miri-results.json', report)
    print('Exported both completed Miri models, six rejected canaries and signed toolchain/source provenance')


if __name__ == '__main__':
    main()
