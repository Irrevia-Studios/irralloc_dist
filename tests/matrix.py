#!/usr/bin/env python3
"""Run the allocator's offline production and instrumentation profiles."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from hardening import TARGET, configure_rust
from toolchain import command_tools
from record_verification import verified_checks, verified_profile_checks
from validation import completed_build, matching_build_source, require

PROFILES = {
    'production': {},
    'cache': {'RUST_UB_CHECKS': 'true', 'CANARY_CACHE': 'true',
              'ISOLATED_VA_BUDGET': '134217728', 'GUARDED_SAMPLE_RATE': '0',
              'ADJACENT_CANARY_ALWAYS': 'true', 'ADJACENT_CANARY_SAMPLE_RATE': '0'},
    'cache-reuse': {'RUST_UB_CHECKS': 'true', 'CANARY_CACHE': 'true',
                    'TRUSTED_CANARY_SAMPLE_RATE': '1',
                    'ISOLATED_VA_BUDGET': '134217728',
                    'ADJACENT_CANARY_SAMPLE_RATE': '1',
                    'GUARDED_SAMPLE_RATE': '0', 'SLAB_QUARANTINE_RANDOM_LENGTH': '0',
                    'SLAB_QUARANTINE_QUEUE_LENGTH': '0', 'FREE_SLABS_MIN_REUSE_DELAY': '0'},
    'default-ub': {'RUST_UB_CHECKS': 'true'},
    'no-cache': {'RUST_UB_CHECKS': 'true', 'CANARY_CACHE': 'false'},
    'no-canary': {'RUST_UB_CHECKS': 'true', 'SLAB_CANARY': 'false',
                  'GUARDED_SAMPLE_RATE': '0'},
    'adjacent-off': {'RUST_UB_CHECKS': 'true', 'ADJACENT_CANARY_SAMPLE_RATE': '0',
                     'GUARDED_SAMPLE_RATE': '0'},
    'chacha-canary': {'RUST_UB_CHECKS': 'true', 'CANARY_BACKEND': 'chacha'},
    'xor-canary': {'RUST_UB_CHECKS': 'true', 'CANARY_BACKEND': 'xor'},
    'forced-sampling': {'RUST_UB_CHECKS': 'true', 'GUARDED_SAMPLE_RATE': '1',
                        'TRUSTED_CANARY_SAMPLE_RATE': '1'},
    'compact': {'RUST_UB_CHECKS': 'true', 'EXTENDED_SIZE_CLASSES': 'false',
                'LARGE_SIZE_CLASSES': 'false', 'N_ARENA': '2',
                'CLASS_REGION_SIZE': '67108864', 'STATS': 'true', 'NATIVE': 'false'},
    'random-layout': {'RUST_UB_CHECKS': 'true', 'N_ARENA': '3',
                      'GUARD_SLABS_INTERVAL': '4', 'SLAB_QUARANTINE_RANDOM_LENGTH': '0',
                      'SLAB_QUARANTINE_QUEUE_LENGTH': '0', 'SLAB_QUARANTINE_MIN_LENGTH': '0',
                      'FREE_SLABS_MIN_REUSE_DELAY': '0',
                      'FREE_SLABS_QUARANTINE_RANDOM_LENGTH': '0', 'GUARDED_SAMPLE_RATE': '0'},
    'single-arena': {'RUST_UB_CHECKS': 'true', 'N_ARENA': '1',
                     'CLASS_REGION_SIZE': '67108864', 'SEAL_METADATA': 'false',
                     'ZERO_ON_FREE': 'false', 'WRITE_AFTER_FREE_CHECK': 'false',
                     'KERNEL_GUARDS': 'false', 'STATS': 'true', 'NATIVE': 'false'},
    'tiny-metadata': {'RUST_UB_CHECKS': 'true', 'TYPE_METADATA_REGION_SIZE': '4096',
                      'SLAB_QUARANTINE_RANDOM_LENGTH': '0', 'SLAB_QUARANTINE_QUEUE_LENGTH': '0'},
    'enforced-mpk': {'RUST_UB_CHECKS': 'true', 'ENFORCE_METADATA': 'true'},
    'gvisor-disabled': {'RUST_UB_CHECKS': 'true', 'GVISOR_COMPAT': 'false'},
    'tolerant': {'RUST_UB_CHECKS': 'true', 'TOLERATE_REFCOUNT_TYPE_MISMATCH': 'true'},
    'warnings-fatal': {'RUST_UB_CHECKS': 'true', 'WARNINGS_ARE_ERRORS': 'true',
                       'TOLERATE_REFCOUNT_TYPE_MISMATCH': 'true'},
    'zero-on-alloc': {'RUST_UB_CHECKS': 'true', 'ZERO_ON_FREE': 'false',
                      'ZERO_ON_ALLOC': 'true', 'WRITE_AFTER_FREE_CHECK': 'false',
                      'CLASS_REGION_SIZE': '67108864'},
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', default=str(ROOT / 'builds/matrix'))
    parser.add_argument('--profiles', nargs='+', choices=list(PROFILES), default=list(PROFILES))
    parser.add_argument('--reuse-build', action='store_true',
                        help='Verify completed builds whose recorded options and source inputs match.')
    parser.add_argument('--skip-probes', action='store_true')
    args = parser.parse_args()
    if len(set(args.profiles)) != len(args.profiles):
        parser.error('Choose each profile once')
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    removed = {'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
               'CARGO_TARGET_DIR', 'IRRALLOC_RUST_INVOCATION_LOG', 'LD_PRELOAD'}
    base = {key: value for key, value in os.environ.items()
            if not key.startswith('CONFIG_') and key not in removed}
    base['CARGO_NET_OFFLINE'] = 'true'
    summary = {'target': TARGET, 'requested_profiles': args.profiles, 'complete': False,
               'profiles': [], 'commands': []}
    report = out / 'matrix-results.json'

    def save():
        temporary = report.with_suffix('.json.tmp')
        temporary.write_text(json.dumps(summary, indent=2) + '\n')
        temporary.replace(report)

    def run(command, env, log):
        command = command_tools(command, env)
        print('RUN ' + ' '.join(command), flush=True)
        start = time.monotonic()
        with log.open('w') as stream:
            result = subprocess.run(command, cwd=ROOT, env=env, stdout=stream,
                                    stderr=subprocess.STDOUT, timeout=1800)
        summary['commands'].append({'command': command, 'log': str(log),
                                    'returncode': result.returncode,
                                    'seconds': time.monotonic() - start})
        save()
        if result.returncode:
            print(log.read_text()[-6000:], file=sys.stderr)
            raise SystemExit(result.returncode)
        print('\n'.join(log.read_text().splitlines()[-2:]), flush=True)

    save()
    for name in args.profiles:
        directory = out / name
        directory.mkdir(exist_ok=True)
        configuration = {'CONFIG_' + key: value for key, value in PROFILES[name].items()}
        env = {**base, **configuration, 'BUILD_DIR': str(directory)}
        complete = directory / 'build-complete.json'
        if not args.reuse_build or not complete.is_file():
            run([sys.executable, ROOT / 'build.py'], env, directory / 'build.log')
        built_configuration, _, marker = completed_build(directory)
        require(built_configuration == configuration, 'Completed build options differ for ' + name)
        matching_build_source(directory, ROOT, marker)
        if name == 'tiny-metadata':
            drivers = ['tests/metadata_pool_check.py', 'tests/refcount_check.py']
        elif name == 'enforced-mpk':
            drivers = ['verify.py', 'tests/refcount_check.py']
        else:
            drivers = ['verify.py', 'tests/review_check.py']
        if name not in ('tiny-metadata', 'tolerant', 'warnings-fatal'):
            drivers += ['tests/compatibility_check.py']
        elif name in ('tolerant', 'warnings-fatal'):
            drivers = ['tests/compatibility_check.py', 'tests/review_check.py']
        drivers += ['tests/gvisor_check.py']
        for driver in drivers:
            verify_env = base.copy()
            if name == 'production':
                # Recorded defaults must also win over a contaminated calling shell.
                verify_env.update(CONFIG_N_ARENA='9999', CONFIG_RUST_UB_CHECKS='true')
            run([sys.executable, ROOT / driver, '--build-dir', directory],
                verify_env, directory / (Path(driver).stem + '.log'))
        if name == 'enforced-mpk':
            lint_env = {**base, **configuration}
            configure_rust(lint_env, True)
            flags = json.loads((directory / 'hardening.json').read_text())['rust_flags']
            lint_env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
            run(['cargo', 'clippy', '--no-deps', '--release', '--frozen', '--target', TARGET,
                 '--target-dir', directory / 'rust', '--', '-W', 'clippy::all',
                 '-W', 'clippy::pedantic', '-W', 'clippy::nursery', '-W', 'clippy::cargo',
                 '-W', 'clippy::restriction', '-D', 'warnings'],
                lint_env, directory / 'clippy.log')
        evidence = {}
        _, library, current_marker = completed_build(directory)
        require(current_marker == marker, 'Completed build changed during verification for ' + name)
        digest = marker['binary_sha256']
        for filename in ('verification-results.json', 'reference-results.json',
                         'review-results.json', 'metadata-pool-results.json', 'compatibility-results.json',
                         'wrapper-results.json', 'gvisor-results.json'):
            path = directory / filename
            if path.is_file():
                content = json.loads(path.read_text())
                checks = verified_profile_checks(filename, content, configuration, digest)
                evidence[filename] = len(checks)
                if 'capabilities' in content:
                    evidence['capabilities'] = content['capabilities']
        summary['profiles'].append({'name': name, 'configuration': configuration,
                                    'binary_bytes': len(library),
                                    'binary_sha256': digest,
                                    'checks': evidence})
        save()
        print('PASS profile ' + name, flush=True)
    if not args.skip_probes:
        summary['rust_cfi_dispatch'] = []
        for name in ('production', 'default-ub'):
            if name not in args.profiles:
                continue
            dispatch_out = out / ('rust-cfi-' + name)
            run([sys.executable, ROOT / 'tests/rust_cfi_check.py', '--build-dir', out / name,
                 '--output', dispatch_out], base, out / ('rust-cfi-' + name + '.log'))
            dispatch_report = dispatch_out / 'rust-cfi-results.json'
            dispatch = json.loads(dispatch_report.read_text())
            checks = verified_checks('rust-cfi-results.json', dispatch, dispatch['configuration'])
            if (dispatch['allocator_sha256'] != hashlib.sha256((out / name / 'libirralloc.so').read_bytes()).hexdigest()
                    or not all(hashlib.sha256((ROOT / p).read_bytes()).hexdigest() == digest
                               for p, digest in dispatch['sources'].items())):
                raise SystemExit('Rust CFI dispatch inputs changed: ' + str(dispatch_report))
            summary['rust_cfi_dispatch'].append(dict(profile=name, report=str(dispatch_report),
                sha256=hashlib.sha256(dispatch_report.read_bytes()).hexdigest(), checks=len(checks)))
            save()
        probe_env = {**base, 'CONFIG_RUST_UB_CHECKS': 'true',
                     'PROBE_DIR': str(out / 'hardening-probes')}
        run([sys.executable, ROOT / 'tests/hardening_probes.py'], probe_env, out / 'hardening-probes.log')
        run([sys.executable, ROOT / 'tests/optimization_probes.py', '--output', out / 'optimization-probes'],
            probe_env, out / 'optimization-probes.log')
    summary['complete'] = True
    save()
    print('Completed ' + str(len(summary['profiles'])) + ' profiles; ' + str(report), flush=True)


if __name__ == '__main__':
    main()
