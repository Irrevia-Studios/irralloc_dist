#!/usr/bin/env python3
"""Select the verified upstream compiler installations for Debian package builds."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--llvm-root', default=os.environ.get('IRRALLOC_LLVM_ROOT'))
    parser.add_argument('--rust-root', default=os.environ.get('IRRALLOC_RUST_ROOT'))
    parser.add_argument('--record')
    parser.add_argument('command', nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.record:
        Path(args.record).unlink(missing_ok=True)
    profile_path = ROOT / 'packaging/official-toolchain.json'
    profile = json.loads(profile_path.read_text())
    if not args.llvm_root or not args.rust_root:
        parser.error('Set IRRALLOC_LLVM_ROOT and IRRALLOC_RUST_ROOT to the verified official installations')
    llvm = Path(args.llvm_root).resolve()
    rust = Path(args.rust_root).resolve()
    observed, hashes = {}, {}
    for kind, prefix in [('llvm', llvm), ('rust', rust)]:
        for name, expected in profile[kind + '_tools'].items():
            path = prefix / 'bin' / name
            if not path.is_file():
                parser.error('Official tool missing: ' + str(path))
            real = path.resolve()
            if real not in hashes:
                hashes[real] = digest(real)
            if hashes[real] != expected:
                parser.error('Official tool hash mismatch: ' + str(path))
            observed[name] = dict(path=str(path), sha256=expected)
    for name, expected in profile['rust_sources'].items():
        path = rust / 'lib/rustlib/src/rust/library' / name
        if not path.is_file() or digest(path) != expected:
            parser.error('Matching official rust-src missing or mismatched: ' + str(path))
    resource = llvm / 'lib/clang' / profile['llvm_version'].split('.')[0] / 'include'
    if not all((resource / name).is_file() for name in ('stddef.h', 'stdarg.h', 'stdatomic.h')):
        parser.error('Official Clang resource headers missing: ' + str(resource))
    host_libs = rust / 'lib/rustlib/x86_64-unknown-linux-gnu/lib'
    if not list(host_libs.glob('libstd-*.rlib')):
        parser.error('Official rust-std host component missing: ' + str(host_libs))
    # Official release binaries still depend on the selected host's loader and
    # system libraries. Inspect every distinct executable, including Clippy and
    # formatting tools, rather than relying on packages installed by provisioning.
    runtime_libraries = {}
    for path in hashes:
        result = subprocess.run(['ldd', str(path)], text=True, capture_output=True,
                                timeout=30, check=False)
        if result.returncode or 'not found' in result.stdout:
            parser.error('Unresolved official-tool runtime dependencies: ' + str(path)
                         + '\n' + result.stdout + result.stderr)
        for line in result.stdout.splitlines():
            match = re.search(r'(?:=>\s+)?(/\S+)\s+\(0x[0-9a-f]+\)', line)
            if match:
                library = Path(match.group(1)).resolve()
                if str(library) not in runtime_libraries:
                    runtime_libraries[str(library)] = digest(library)
    env = os.environ.copy()
    env.pop('IRRALLOC_TOOLS_READY', None)
    env['PATH'] = os.pathsep.join([str(llvm / 'bin'), str(rust / 'bin'), env.get('PATH', '')])
    roles = dict(CC='clang', CXX='clang++', LD='ld.lld', AR='llvm-ar', NM='llvm-nm',
                 READELF='llvm-readelf', OBJDUMP='llvm-objdump', STRIP='llvm-strip',
                 CLANG_FORMAT='clang-format', OPT='opt', LLVM_LINK='llvm-link',
                 LLVM_DIS='llvm-dis', LLVM_AS='llvm-as', LLVM_MODEXTRACT='llvm-modextract',
                 LLVM_BCANALYZER='llvm-bcanalyzer', LLVM_CAT='llvm-cat')
    for role, name in roles.items():
        env[role] = str(llvm / 'bin' / name)
    for role, name in dict(RUSTC='rustc', CARGO='cargo', RUSTFMT='rustfmt',
                           CARGO_CLIPPY='cargo-clippy', CLIPPY_DRIVER='clippy-driver').items():
        env[role] = str(rust / 'bin' / name)
    env.update(CARGO_NET_OFFLINE='true', RUSTUP_AUTO_INSTALL='0', RUSTUP_TOOLCHAIN=str(rust))
    if args.record:
        destination = Path(args.record)
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(json.dumps(dict(complete=True, profile_sha256=digest(profile_path),
            tools=observed, rust_sources=profile['rust_sources'],
            runtime_libraries=runtime_libraries), indent=2) + '\n')
    command = args.command
    if command[:1] == ['--']:
        command = command[1:]
    if command:
        return subprocess.run(command, env=env, check=False).returncode
    print('Official LLVM ' + profile['llvm_version'] + ' and Rust ' + profile['rust_version'] + ' verified')
    return 0


if __name__ == '__main__':
    sys.exit(main())
