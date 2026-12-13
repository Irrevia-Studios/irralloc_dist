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
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from signature_policy import verified_primary

RUST_TARGET = 'x86_64-unknown-linux-gnu'


def run(command):
    result = subprocess.run(list(map(str, command)), capture_output=True, text=True)
    if result.returncode:
        print(result.stdout, end='', file=sys.stderr)
        print(result.stderr, end='', file=sys.stderr)
        result.check_returncode()
    return result


def verify(path, expected):
    with path.open('rb') as stream:
        actual = hashlib.file_digest(stream, 'sha256').hexdigest()
    if actual != expected:
        raise SystemExit('Checksum mismatch: ' + path.name)


def download(url, path, *, sha256=None):
    signature_suffixes = ('.asc', '.sig')
    url_path = unquote(urlsplit(url).path).lower()
    if not sha256 and (url_path.endswith(signature_suffixes)
                       or path.name.lower().endswith(signature_suffixes)):
        raise SystemExit('Missing SHA-256 pin: ' + path.name)
    run(['curl', '--fail', '--silent', '--show-error', '--location',
         '--proto', '=https', '--proto-redir', '=https', '--retry', '3',
         '--max-time', '900', url, '-o', path])
    if sha256 is not None:
        verify(path, sha256)
    return path


def llvm_tools():
    profile = json.loads((ROOT / 'packaging/official-toolchain.json').read_text())
    # Keep the multicall link targets and the symbolizer for sanitizer reports.
    return set(profile['llvm_tools']) | {
        'clang-23', 'lld', 'llvm-readobj', 'llvm-objcopy', 'llvm-ranlib', 'llvm-symbolizer'}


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


def miri_pin():
    names = ('NIGHTLY', 'NIGHTLY_COMMIT', 'NIGHTLY_MANIFEST_SIGNATURE_SHA256')
    settings = {}
    for node in ast.parse((ROOT / 'tests/miri_check.py').read_text()).body:
        if (isinstance(node, ast.Assign) and len(node.targets) == 1
                and isinstance(node.targets[0], ast.Name)
                and node.targets[0].id in names):
            settings[node.targets[0].id] = ast.literal_eval(node.value)
    return tuple(settings[name] for name in names)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    for name in ('miri', 'kani', 'loom'):
        modes.add_argument('--' + name, action='store_true')
    args = parser.parse_args()
    native_tools = not any((args.miri, args.kani, args.loom))
    prefix = Path(os.environ['RUNNER_TEMP']) / 'irralloc-toolchain'
    if prefix.exists():
        raise SystemExit('Toolchain directory must be fresh')
    prefix.mkdir()
    downloads = prefix / 'downloads'
    downloads.mkdir()

    profile = json.loads((ROOT / 'packaging/official-toolchain.json').read_text())
    kani = None
    nightly, nightly_commit = None, None
    signature_sha256 = profile['rust_release_signature_sha256']
    if args.miri:
        nightly, nightly_commit, signature_sha256 = miri_pin()
    if args.kani:
        kani = json.loads((ROOT / 'tests/kani/toolchain.json').read_text())
        if kani['target'] != RUST_TARGET or not kani['compiler'].startswith('nightly-'):
            raise SystemExit('Unexpected Kani release target or compiler channel')
        nightly, nightly_commit = kani['compiler'].removeprefix('nightly-'), kani['compiler_commit']
        signature_sha256 = kani['compiler_signature_sha256']
    channel = (nightly + '/channel-rust-nightly' if nightly
               else 'channel-rust-' + profile['rust_version'])
    url = 'https://static.rust-lang.org/dist/' + channel + '.toml'
    manifest = download(url, downloads / 'manifest.toml')
    signature = download(url + '.asc', downloads / 'manifest.toml.asc', sha256=signature_sha256)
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
    if nightly:
        if data['date'] != nightly or data['pkg']['rustc']['git_commit_hash'] != nightly_commit:
            raise SystemExit('Nightly distribution does not match the pinned compiler')
    elif data['pkg']['rustc']['version'].split()[0] != profile['rust_version']:
        raise SystemExit('Rust distribution does not match the pinned compiler')
    components = ['rustc', 'cargo', 'rust-std']
    if args.miri:
        components += ['rust-src', 'miri-preview']
    if native_tools:
        components += ['rust-src', 'clippy-preview', 'rustfmt-preview']
    rust = prefix / 'rust'
    for name in components:
        target = data['pkg'][name]['target']['*' if name == 'rust-src' else RUST_TARGET]
        archive = download(target['xz_url'], downloads / target['xz_url'].rsplit('/', 1)[-1])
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
    if kani:
        archive = download(kani['archive'], downloads / 'kani.tar.gz')
        verify(archive, kani['sha256'])
        with tarfile.open(archive, 'r:gz') as stream:
            stream.extractall(prefix, filter='data')
        release = prefix / ('kani-' + kani['version'])
        compiler_name = kani['compiler'] + '-' + kani['target']
        if (release / 'rust-toolchain-version').read_text().strip() != compiler_name:
            raise SystemExit('Kani release compiler does not match the pin')
        expected_rustc = 'rustc ' + data['pkg']['rustc']['version']
        if (release / 'rustc-version').read_text().strip() != expected_rustc:
            raise SystemExit('Kani release compiler version does not match the signed manifest')
        cbmc = run([release / 'bin/cbmc', '--version']).stdout.split()
        if not cbmc or cbmc[0] != kani['cbmc_version']:
            raise SystemExit('Unexpected bundled CBMC version')
        paths.append(str(release / 'bin'))
    if native_tools:
        asset = profile['llvm_archive']
        archive = download(asset['url'], downloads / 'llvm.tar.zst')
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
