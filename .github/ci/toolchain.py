#!/usr/bin/env python3
"""Install fresh official compiler components verified before extraction."""
import argparse
import ast
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from signature_policy import verified_primary


def run(command):
    result = subprocess.run(list(map(str, command)), capture_output=True, text=True)
    if result.returncode:
        print(result.stdout, end='', file=sys.stderr)
        print(result.stderr, end='', file=sys.stderr)
        result.check_returncode()
    return result


def llvm_tools():
    profile = json.loads((ROOT / 'packaging/official-toolchain.json').read_text())
    # Keep the link targets of the pinned release's multicall tool aliases.
    return set(profile['llvm_tools']) | {
        'clang-23', 'lld', 'llvm-readobj', 'llvm-objcopy', 'llvm-ranlib'}


def extract_llvm(archive, destination):
    paths = ['*/bin/' + name for name in sorted(llvm_tools())]
    paths += ['*/include', '*/lib/clang', '*/lib/x86_64-unknown-linux-gnu',
              '*/lib/LLVMPolly.so']
    run(['tar', '--use-compress-program=zstd --decompress --long=30',
         '-xf', archive, '-C', destination, '--strip-components=1',
         '--wildcards', '--no-wildcards-match-slash', *paths])


def checkout_config(prefix, checkout):
    config = prefix / 'gitconfig'
    run(['git', 'config', '--file', config, '--add', 'safe.directory', checkout.resolve()])
    return config


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--miri', action='store_true')
    args = parser.parse_args()
    prefix = Path(os.environ['RUNNER_TEMP']) / 'irralloc-toolchain'
    if prefix.exists():
        raise SystemExit('Toolchain directory must be fresh')
    prefix.mkdir()
    downloads = prefix / 'downloads'
    downloads.mkdir()

    def download(url, name):
        path = downloads / name
        run(['curl', '--fail', '--silent', '--show-error', '--location',
             '--proto', '=https', '--proto-redir', '=https', '--retry', '3',
             '--max-time', '900', url, '-o', path])
        return path

    def verify(path, expected):
        with path.open('rb') as stream:
            actual = hashlib.file_digest(stream, 'sha256').hexdigest()
        if actual != expected:
            raise SystemExit('Checksum mismatch: ' + path.name)

    profile = json.loads((ROOT / 'packaging/official-toolchain.json').read_text())
    settings = {}
    for node in ast.parse((ROOT / 'tests/miri_check.py').read_text()).body:
        if (isinstance(node, ast.Assign) and len(node.targets) == 1
                and isinstance(node.targets[0], ast.Name)
                and node.targets[0].id in ('NIGHTLY', 'NIGHTLY_COMMIT')):
            settings[node.targets[0].id] = ast.literal_eval(node.value)
    channel = (settings['NIGHTLY'] + '/channel-rust-nightly' if args.miri
               else 'channel-rust-' + profile['rust_version'])
    url = 'https://static.rust-lang.org/dist/' + channel + '.toml'
    manifest = download(url, 'manifest.toml')
    signature = download(url + '.asc', 'manifest.toml.asc')
    keyring = prefix / 'gnupg'
    keyring.mkdir(mode=0o700)
    public_key = keyring / 'release-key.gpg'
    run(['gpg', '--homedir', keyring, '--batch', '--dearmor', '--output', public_key,
         ROOT / '.github/ci/rust-release-key.asc'])
    status = run(['gpg', '--homedir', keyring, '--batch', '--no-default-keyring',
                  '--keyring', public_key, '--status-fd', '1',
                  '--verify', signature, manifest]).stdout
    key = profile['rust_release_key']
    if not verified_primary(status, key):
        raise SystemExit('Invalid or unexpected Rust release signature')
    data = tomllib.loads(manifest.read_text())
    if args.miri:
        if (data['date'] != settings['NIGHTLY']
                or data['pkg']['rustc']['git_commit_hash'] != settings['NIGHTLY_COMMIT']):
            raise SystemExit('Miri distribution does not match the pinned compiler')
    elif data['pkg']['rustc']['version'].split()[0] != profile['rust_version']:
        raise SystemExit('Rust distribution does not match the pinned compiler')
    components = ['rustc', 'cargo', 'rust-std', 'rust-src']
    components += ['miri-preview'] if args.miri else ['clippy-preview', 'rustfmt-preview']
    rust = prefix / 'rust'
    for name in components:
        target = data['pkg'][name]['target']['*' if name == 'rust-src' else 'x86_64-unknown-linux-gnu']
        archive = download(target['xz_url'], target['xz_url'].rsplit('/', 1)[-1])
        verify(archive, target['xz_hash'])
        stage = prefix / 'extract'
        stage.mkdir()
        with tarfile.open(archive, 'r:xz') as stream:
            stream.extractall(stage, filter='data')
        installer = next(stage.glob('*/install.sh'))
        run(['sh', installer, '--prefix=' + str(rust), '--disable-ldconfig'])
        shutil.rmtree(stage)
        archive.unlink()
    paths = [str(rust / 'bin')]
    if not args.miri:
        asset = profile['llvm_archive']
        archive = download(asset['url'], 'llvm.tar.zst')
        verify(archive, asset['digest'].removeprefix('sha256:'))
        llvm = prefix / 'llvm'
        llvm.mkdir()
        extract_llvm(archive, llvm)
        archive.unlink()
        env = dict(os.environ, IRRALLOC_LLVM_ROOT=str(llvm), IRRALLOC_RUST_ROOT=str(rust))
        subprocess.run(['python3', str(ROOT / 'packaging/official_toolchain.py')], env=env, check=True)
        paths.insert(0, str(llvm / 'bin'))
    with open(os.environ['GITHUB_PATH'], 'a') as stream:
        stream.write('\n'.join(paths) + '\n')
    home = prefix / 'cargo-home'
    home.mkdir()
    (home / 'config.toml').write_text('[net]\noffline = true\n[build]\nincremental = false\n')
    git_config = checkout_config(prefix, ROOT)
    with open(os.environ['GITHUB_ENV'], 'a') as stream:
        stream.write('GIT_CONFIG_GLOBAL=' + str(git_config) + '\n')
        stream.write('CARGO_HOME=' + str(home) + '\n')
        stream.write('IRRALLOC_CI_RUST=' + str(rust) + '\n')
    shutil.rmtree(downloads)


if __name__ == '__main__':
    main()
