#!/usr/bin/env python3
"""Export completed profile evidence and freshly inspect the tested ELF files."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import command_tools
from validation import completed_build, matching_build_source, require
ENV = os.environ.copy()
REPORTS = ['build-results.json', 'build-source.json', 'configuration.json', 'hardening.json',
           'build-complete.json', 'core-sysroot.json', 'rust-invocations.jsonl',
           'toolchain.json', 'native-policy.json', 'layout.json', 'wrapper-results.json',
           'verification-results.json', 'reference-results.json', 'review-results.json',
           'metadata-pool-results.json', 'compatibility-results.json', 'gvisor-results.json']
LOGS = ['build.log', 'verify.log', 'review_check.log', 'refcount_check.log',
        'metadata_pool_check.log', 'clippy.log', 'compatibility_check.log']


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(args, *, required=True):
    args = command_tools(args, ENV)
    try:
        result = subprocess.run(args, cwd=ROOT, env=ENV, capture_output=True, text=True, timeout=60)
    except OSError as error:
        if required:
            raise
        return dict(command=args, returncode=None, stdout='', stderr=str(error))
    if result.returncode and required:
        raise SystemExit(result.stdout + result.stderr)
    return dict(command=args, returncode=result.returncode,
                stdout=result.stdout, stderr=result.stderr)


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')


def cet_observations(notes, entry):
    """Keep ELF compatibility notes separate from observed entry instructions."""
    return dict(ibt_note='IBT' in notes, shstk_note='SHSTK' in notes,
                malloc_endbr64=re.search(r'<malloc[^>]*>:\n[^\n]*\bendbr64\b', entry) is not None)


def nonexecutable_stack(segments):
    """Read every permission token between stack sizes and alignment."""
    entries = [line.split() for line in segments.splitlines()
               if line.split()[:1] == ['GNU_STACK']]
    return (len(entries) == 1 and len(entries[0]) >= 8
            and ''.join(entries[0][6:-1]) in ('R', 'W', 'RW'))


def verified_checks(filename, content, configuration):
    """Reject interrupted reports even when every recorded prefix check passed."""
    checks = content.get('checks', [])
    if not checks or not all(isinstance(c, dict) and c.get('passed') is True for c in checks):
        raise SystemExit('Missing or failed verification checks: ' + filename)
    terminals = {
        'verification-results.json': 'ABI visibility and trap-runtime dependency assertions',
        'reference-results.json': 'reference state rejects retired-zero',
        'review-results.json': 'owned Rust strict Clippy audit',
        'compatibility-results.json': 'restart requires capacity pressure and sustained waste; recommendation is sticky',
        'wrapper-results.json': 'format tests/rust-wrapper/Cargo.toml',
        'rust-cfi-results.json': 'Rust CFI indirect dispatch completed',
        'gvisor-results.json': 'gVisor syscall compatibility checks completed',
    }
    if filename in ('rust-cfi-results.json', 'gvisor-results.json') and content.get('complete') is not True:
        raise SystemExit('Incomplete focused evidence: ' + filename)
    if configuration.get('CONFIG_ENFORCE_METADATA') == 'true':
        if filename == 'verification-results.json' and content.get('capabilities', {}).get('pkey_available') is False:
            terminals[filename] = 'sealed configuration compiler warnings'
        elif filename == 'compatibility-results.json':
            terminals[filename] = 'compile compatibility fixture'
    if filename == 'metadata-pool-results.json':
        command = checks[-1].get('command', [])
        complete = (len(checks) == 6 and len(command) > 1 and command[1] == 'clippy'
                    and [check.get('command', [])[-1:] for check in checks[2:5]]
                    == [['compiler'], ['privileged'], ['compiler-privileged']])
    else:
        complete = filename in terminals and checks[-1].get('label') == terminals[filename]
    if not complete:
        raise SystemExit('Incomplete verification evidence (terminal check missing): ' + filename)
    return checks


def verified_profile_checks(filename, content, configuration, binary_sha256):
    """Check the identity and completion of a live profile report."""
    require(content.get('configuration') == configuration,
            'Verification report configuration differs from the build: ' + filename)
    require(content.get('binary_sha256') == binary_sha256,
            'Verification report library digest is missing or differs: ' + filename)
    return verified_checks(filename, content, configuration)


def completed_matrix(directory):
    path = directory / 'matrix-results.json'
    matrix = json.loads(path.read_text())
    names = [profile['name'] for profile in matrix.get('profiles', [])]
    require(names, 'No completed matrix profiles in ' + str(path))
    require(len(set(names)) == len(names), 'Duplicate matrix profiles in ' + str(path))
    commands = matrix.get('commands', [])
    require(commands and all(c.get('returncode') == 0 for c in commands),
            'Missing or failed matrix commands in ' + str(path))
    # Historical manifests list the finished profiles but lack the requested list.
    if 'complete' in matrix or 'requested_profiles' in matrix:
        require(matrix.get('complete') is True and matrix.get('requested_profiles') == names,
                'Incomplete matrix in ' + str(path))
    return matrix


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--native', required=True)
    parser.add_argument('--libcxx', required=True)
    parser.add_argument('--no-cxx', required=True)
    parser.add_argument('--development', required=True)
    parser.add_argument('--benchmark', help='Optional completed benchmark directory; omitted exports make no performance claim.')
    parser.add_argument('--output', default=str(ROOT / 'verification'))
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    date = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    records = dict(date=date, target='x86_64-unknown-linux-gnu', profiles=[], commands=[],
                   source_commit=command(['git', 'rev-parse', 'HEAD'])['stdout'].strip(),
                   miri='Bookkeeping model; use matching interpreter results for Miri coverage')
    elf_records = []
    runtime_paths = set()

    def export_profile(name, directory, library_name, profile=None):
        directory = directory.resolve()
        configuration, library, marker = completed_build(directory)
        build_source = matching_build_source(directory, ROOT, marker)
        require(build_source.get('revision') == records['source_commit'],
                'Completed build revision differs from the exported source commit for ' + name)
        binary = directory / 'libirralloc.so'
        digest = marker['binary_sha256']
        if profile is not None:
            require(profile.get('binary_sha256') == digest and profile.get('configuration') == configuration,
                    'Completed matrix profile differs from the build for ' + name)
        item = dict(name=name, configuration=configuration,
                    build_directory=str(directory), evidence_directory=name,
                    cxx_standard_library=library_name, binary_bytes=len(library),
                    binary_sha256=digest, checks={})
        destination = out / name
        destination.mkdir(exist_ok=True)
        for filename in REPORTS + LOGS:
            source = directory / filename
            if not source.is_file():
                continue
            if filename.endswith('results.json') and filename != 'build-results.json':
                content = json.loads(source.read_text())
                checks = verified_profile_checks(filename, content, configuration, digest)
                item['checks'][filename] = len(checks)
                if 'capabilities' in content:
                    item['checks']['capabilities'] = content['capabilities']
            shutil.copyfile(source, destination / filename)
        require(item['checks'], 'No verification checks for ' + name)
        inspection = [command(['llvm-readelf', option, binary]) for option in ['-lW', '-dW', '-nW', '-SW']]
        segments, dynamic, notes, sections = [r['stdout'] for r in inspection]
        entry = command(['llvm-objdump', '-d', '--disassemble-symbols=malloc', binary])
        inspection.append(entry)
        cet = cet_observations(notes, entry['stdout'])
        needed = re.findall(r'\(NEEDED\).*?\[(.*?)\]', dynamic)
        properties = dict(relro='GNU_RELRO' in segments,
                          nonexecutable_stack=nonexecutable_stack(segments),
                          bind_now='BIND_NOW' in dynamic, noopen='NOOPEN' in dynamic,
                          cet_instrumentation=cet['shstk_note'] and cet['malloc_endbr64'],
                          no_debug_sections='.debug_' not in sections,
                          packed_relative_relocations='(RELR)' in dynamic,
                          profile_symbol_policy=('.symtab' in sections) == (item['configuration'].get('CONFIG_RUST_UB_CHECKS', 'false') == 'true'))
        require(all(properties.values()), (name, properties))
        if library_name == 'libc++':
            # --as-needed can retain only libc++abi for new/delete support.
            require(any('libc++abi.' in x for x in needed), "Validation failed: any('libc++abi.' in x for x in needed)")
            require(not any('libstdc++.' in x for x in needed), "Validation failed: not any('libstdc++.' in x for x in needed)")
        else:
            require(any('libstdc++.' in x for x in needed), "Validation failed: any('libstdc++.' in x for x in needed)")
        elf_records.append(dict(profile=name, binary_sha256=digest,
                                standard_library=library_name, needed=needed,
                                cet_observations=cet,
                                **properties, commands=inspection))
        runtime = command(['ldd', binary])
        for path in re.findall(r'(?:=>\s+|^\s*)(/\S+)', runtime['stdout'], re.M):
            runtime_paths.add(path)
        item['runtime_resolution'] = runtime
        verification = directory / 'verification-results.json'
        if verification.is_file():
            checks = json.loads(verification.read_text())['checks']
            cpp = next((check for check in checks if check.get('label') ==
                        'tagged bad_alloc, nothrow and application new_handler exceptions'), None)
            if cpp:
                require(cpp['stdout'].strip() == library_name, "Validation failed: cpp['stdout'].strip() == library_name")
                consumer = command(['ldd', cpp['command'][0]])
                item['cxx_consumer_runtime_resolution'] = consumer
                for path in re.findall(r'(?:=>\s+|^\s*)(/\S+)', consumer['stdout'], re.M):
                    runtime_paths.add(path)
        records['profiles'].append(item)

    for label, path, library in [('native', args.native, 'libstdc++'),
                                 ('libcxx', args.libcxx, 'libc++')]:
        directory = Path(path).resolve()
        matrix = completed_matrix(directory)
        records['commands'].extend(matrix['commands'])
        for profile in matrix['profiles']:
            name = profile['name'] if label == 'native' else 'libcxx-' + profile['name']
            export_profile(name, directory / profile['name'], library, profile)
        for filename in ['hardening-probes.json', 'handler-cfi-probes.json']:
            source = directory / 'hardening-probes' / filename
            evidence = json.loads(source.read_text())
            if filename == 'hardening-probes.json':
                expected = {'full-normalized', 'deferred-normalized',
                            'fat-normalized', 'deferred-native-integers'}
                if len(evidence['profiles']) != 4 or {p['name'] for p in evidence['profiles']} != expected:
                    raise SystemExit('Incomplete LTO/CFI probe profiles: ' + str(source))
                full = next(p for p in evidence['profiles'] if p['name'] == 'full-normalized')
                require(full['compatible'] and full['valid_callbacks_succeed'] and full['incompatible_callbacks_trap'], "Validation failed: full['compatible'] and full['valid_callbacks_succeed'] and full['incompatible_callbacks_trap']")
                require(full['full_lto']['complete'] and full['full_lto']['regular_full_lto'], "Validation failed: full['full_lto']['complete'] and full['full_lto']['regular_full_lto']")
            else:
                require(evidence['outcomes']['local']['returncode'] == 0, "Validation failed: evidence['outcomes']['local']['returncode'] == 0")
                require(evidence['outcomes']['external']['returncode'] == 0, "Validation failed: evidence['outcomes']['external']['returncode'] == 0")
                require(evidence['outcomes']['default']['returncode'] == -4, "Validation failed: evidence['outcomes']['default']['returncode'] == -4")
                require(evidence['outcomes']['lto_public']['returncode'] == -4, "Validation failed: evidence['outcomes']['lto_public']['returncode'] == -4")
            shutil.copyfile(source, out / (filename if label == 'native' else 'libcxx-' + filename))
        optimization = directory / 'optimization-probes/optimization-results.json'
        evidence = json.loads(optimization.read_text())
        require(all(check['passed'] for check in evidence['checks']), "Validation failed: all(check['passed'] for check in evidence['checks'])")
        require(evidence['polly']['native_transformed'] and evidence['polly']['combined_lto_transformed'], "Validation failed: evidence['polly']['native_transformed'] and evidence['polly']['combined_lto_transformed']")
        shutil.copyfile(optimization, out / (label + '-optimization-results.json'))
    export_profile('no-cxx', Path(args.no_cxx), 'libstdc++')
    save(out / 'matrix-results.json', records)
    save(out / 'elf-protection.json', dict(date=date, profiles=elf_records,
                                         limit='CET instrumentation does not prove hardware enforcement'))
    for argument, filename in [(args.development, 'development-results.json'),
                               (args.benchmark, 'benchmark-results.json')]:
        if argument is None:
            continue
        shutil.copyfile(Path(argument).resolve() / filename, out / filename)

    environment = dict(date=date, target=records['target'], uname=platform.uname()._asdict(),
                       commands=[command(c) for c in [
                           ['clang', '--version'], ['clang++', '--version'],
                           ['ld.lld', '--version'], ['clang-format', '--version'],
                           ['llvm-ar', '--version'], ['llvm-nm', '--version'],
                           ['llvm-readelf', '--version'], ['llvm-strip', '--version'],
                           ['rustc', '-vV'], ['cargo', '--version'], ['cargo', 'clippy', '--version'],
                           ['rustfmt', '--version'], ['cargo-clippy', '--version'],
                           ['clippy-driver', '--version'], ['gcc', '--version'], ['ldd', '--version']]],
                       cxx_selection={'default': 'libstdc++', 'alternate': 'IRRALLOC_CXX_STDLIB=libc++'},
                       runtimes=[])
    # CPU sysfs can be absent in a valid userspace. Retain that failed optional
    # observation; compiler, ELF and runtime-resolution commands remain required.
    cpu = command(['lscpu', '-J'], required=False)
    environment['commands'].append(cpu)
    environment['cpu_metadata_available'] = cpu['returncode'] == 0
    for path in sorted(runtime_paths):
        resolved = Path(path).resolve(strict=True)
        environment['runtimes'].append(dict(path=path, resolved=str(resolved), sha256=sha(resolved)))
    environment['os'] = dict(line.split('=', 1) for line in Path('/etc/os-release').read_text().splitlines()
                             if '=' in line)
    save(out / 'environment.json', environment)
    tracked = subprocess.check_output(['git', 'ls-files', '-z', '--cached', '--others',
                                      '--exclude-standard'], cwd=ROOT).decode().split('\0')
    files = []
    for name in sorted(set(tracked)):
        if not name or name.startswith(('verification/', 'docs/')) or name in [
            'AGENTS.md', 'README.md', 'third_party.md', 'LICENSE', 'vendor/PATCHES.md']:
            continue
        path = ROOT / name
        files.append(dict(path=name, bytes=path.stat().st_size, sha256=sha(path)))
    save(out / 'source-manifest.json', dict(format=1, date=date,
                                          scope='Build sources, fixtures, configuration and complete vendored trees; owned documentation and verification records excluded.',
                                          files=files))
    print('Exported ' + str(len(records['profiles'])) + ' completed profiles with fresh ELF/source evidence')


if __name__ == '__main__':
    main()
