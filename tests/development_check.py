#!/usr/bin/env python3
"""Record offline owned-source, dependency-tree and developer Cargo checks."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import py_compile
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from hardening import host_rust_flags
from toolchain import command_tools, configure_tools
from dependency_policy import versions


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', default=str(ROOT / 'builds/current-development'))
    parser.add_argument('--source-archive', action='store_true',
                        help='Run source/compiler checks without unavailable Git history audits')
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    env = {key: value for key, value in os.environ.items()
           if not key.startswith('CONFIG_') and key not in ('LD_PRELOAD', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')}
    env.update(CONFIG_RUST_UB_CHECKS='true', CARGO_NET_OFFLINE='true', RUSTC_BOOTSTRAP='1')
    configure_tools(env, out / 'toolchain.json')
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(['--cfg', 'chacha20_backend="soft"', '--cfg', 'poly1305_backend="soft"', *host_rust_flags(env)])
    checks = []
    historical_signatures = []

    def save():
        (out / 'development-results.json').write_text(json.dumps(dict(checks=checks,
            git_history_checked=not args.source_archive,
            historical_patch_signatures=historical_signatures,
            miri='Separate final phase; this driver does not execute the interpreter'), indent=2) + '\n')

    def check(label, passed, **detail):
        checks.append(dict(label=label, passed=passed, **detail))
        save()
        if not passed:
            raise SystemExit(label + ': ' + str(detail))
        print('PASS ' + label, flush=True)

    def run(command, label):
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env=env, text=True, capture_output=True, timeout=180)
        check(label, result.returncode == 0, command=command, returncode=result.returncode,
              stdout=result.stdout, stderr=result.stderr)
        return result.stdout

    for manifest, package in [('Cargo.toml', 'irralloc'), ('tests/primitives/Cargo.toml', None),
                               ('rust/irralloc-allocator/Cargo.toml', None), ('tests/rust-wrapper/Cargo.toml', None)]:
        command = ['cargo', 'fmt', '--manifest-path', ROOT / manifest]
        if package:
            command += ['--package', package]
        run([*command, '--', '--check'], 'format ' + manifest)
        graph = json.loads(run(['cargo', 'metadata', '--offline', '--frozen', '--format-version', '1',
                               '--manifest-path', ROOT / manifest], 'frozen graph ' + manifest))
        members = set(graph['workspace_members'])
        active = {item['name']: item['version'] for item in graph['packages'] if item['id'] not in members}
        expected = ({'irralloc-allocator': '1.0.3'} if 'tests/rust-wrapper' in manifest
                    else {} if 'rust/irralloc-allocator' in manifest else versions())
        check('exact local graph ' + manifest, active == expected and all(item['source'] is None for item in graph['packages']))
    rust = sorted(ROOT.glob('tests/*.rs'))
    run(['rustfmt', '--edition', '2024', '--check', *rust], 'all standalone Rust fixture formatting')
    native = sorted([*ROOT.glob('native/*.[ch]'), *ROOT.glob('native/*.cpp'), *ROOT.glob('include/*.h'),
                     *ROOT.glob('tests/*.[ch]'), *ROOT.glob('tests/*.cpp')])
    run(['clang-format', '--dry-run', '--Werror', *native], 'all owned native formatting')
    for language, clang, gcc, standards, warnings, compatibility in (
        ('c', env['CC'], 'gcc', ('c99', 'c11', 'c17'),
         ('-Wstrict-prototypes', '-Wmissing-prototypes'), ('-Wno-pre-c11-compat',)),
        ('c++', env['CXX'], 'g++', ('c++11', 'c++14', 'c++17', 'c++20'), (),
         ('-Wno-c++98-compat', '-Wno-c++98-compat-pedantic')),
    ):
        # The typed ABI fixes the reserved names. Earlier dialects are tested
        # explicitly where supported; newer declarations may use their own syntax.
        clang_warnings = ('-Weverything', '-Wno-reserved-identifier', *compatibility)
        for compiler, compiler_warnings in ((clang, clang_warnings), (gcc, ())):
            for standard in standards:
                run([compiler, '-std=' + standard, '-Wall', '-Wextra', '-Werror',
                     '-pedantic-errors', *warnings, *compiler_warnings, '-fsyntax-only', '-x', language,
                     '-include', ROOT / 'include/irralloc.h', os.devnull],
                    f'standalone header {Path(compiler).name} {standard}')
    python = sorted([*ROOT.glob('*.py'), *ROOT.glob('tests/*.py'), *ROOT.glob('packaging/*.py')])
    for path in python:
        py_compile.compile(str(path), doraise=True)
    check('owned Python syntax', True, files=[str(path.relative_to(ROOT)) for path in python])
    run(['bash', '-n', ROOT / 'PKGBUILD'], 'Arch package build syntax')
    run([sys.executable, ROOT / 'tests/build_script_check.py', '--output', out / 'build-scripts'],
        'build and evidence failure-path regressions')
    run([sys.executable, '-O', ROOT / 'tests/build_script_check.py', '--output', out / 'build-scripts-optimized'],
        'build and evidence failure paths under optimized Python')
    run([sys.executable, ROOT / 'tests/full_lto_record_check.py', '--output', out / 'full-lto-records'],
        'interrupted and stale full-LTO completion records')
    run([sys.executable, ROOT / 'tests/verification_metadata_check.py', '--output', out / 'metadata'],
        'optional host observations preserve required export failures')
    run([sys.executable, ROOT / 'tests/full_lto_invariants_check.py', '--output', out / 'full-lto-invariants'],
        'full-LTO source-unit, summary and fresh-link invariants')
    run(['cargo', 'build', '--release', '--frozen', '--target-dir', out / 'rust'], 'UB-enabled standalone developer Cargo archive')
    run(['cargo', 'clippy', '--no-deps', '--release', '--frozen', '--target-dir', out / 'rust',
         '--', '-D', 'warnings'], 'developer Cargo all five Clippy groups')
    provenance = json.loads((ROOT / 'vendor/PROVENANCE.json').read_text())
    if not args.source_archive:
        for repository in provenance['repositories']:
            prefix, imported = repository['path'], repository['import_commit']
            installed = run(['git', 'rev-parse', 'HEAD:' + prefix], 'installed tree ' + prefix).strip()
            expected = run(['git', 'rev-parse', imported + '^{tree}'], 'recorded tree ' + prefix).strip()
            check('exact subtree equality ' + prefix, installed == expected, tree=installed, import_commit=imported)
            run(['git', 'diff', '--exit-code', 'HEAD', '--', prefix], 'unchanged vendor working tree ' + prefix)
            if repository.get('patches'):
                delta = run(['git', 'diff', '--name-only', repository['commit'], imported], 'maintained patch paths ' + prefix).splitlines()
                declared = [name for patch in repository['patches'] for name in patch['files']]
                check('exact maintained patch paths ' + prefix, sorted(delta) == sorted(declared))
                for patch in repository['patches']:
                    signature = subprocess.run(['git', 'verify-commit', patch['commit']], cwd=ROOT,
                                               text=True, capture_output=True, timeout=30)
                    historical_signatures.append(dict(commit=patch['commit'], returncode=signature.returncode,
                        stdout=signature.stdout, stderr=signature.stderr,
                        principal_verified=signature.returncode == 0,
                        limit='Historical signer keys may be absent from the current allowed-signers file; this observation does not add trust.'))
                    save()
    for snapshot in provenance.get('snapshots', []):
        directory = ROOT / snapshot['path']
        record = json.loads((ROOT / snapshot['upstream_record']).read_text())
        hashes = {name: hashlib.sha256((directory / name).read_bytes()).hexdigest()
                  for name in record['local_files']}
        check('borrowed snapshot hashes ' + snapshot['path'], hashes == record['local_files'])
        run(['rustfmt', '--edition', '2024', '--check', directory / 'src/lib.rs'],
            'borrowed SipHash formatting')
    run([sys.executable, ROOT / 'tests/siphash_check.py', '--output', out / 'siphash'],
        'borrowed SipHash independent comparisons')
    # Only local relative Markdown targets are checked; no web/network lookup.
    documents = [ROOT / 'README.md', ROOT / 'AGENTS.md', ROOT / 'security.md', ROOT / 'third_party.md',
                 *ROOT.glob('docs/*.md'), ROOT / 'rust/irralloc-allocator/README.md']
    missing = []
    for document in documents:
        for target in re.findall(r'\]\(([^)]+)\)', document.read_text()):
            path = target.split('#', 1)[0]
            if path and '://' not in path and not (document.parent / path).exists():
                missing.append(dict(document=str(document.relative_to(ROOT)), target=target))
    check('owned documentation relative links', not missing, missing=missing)
    check('owned checks source hashes', True, sha256={str(path.relative_to(ROOT)): hashlib.sha256(path.read_bytes()).hexdigest()
          for path in [*python, *rust]})
    print(str(len(checks)) + ' development checks passed')


if __name__ == '__main__':
    main()
