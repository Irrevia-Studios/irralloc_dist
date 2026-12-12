#!/usr/bin/env python3
"""Run pinned maximum-checking Miri profiles without changing production builds."""
import argparse
import datetime
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from rust_lint_policy import RUST_LINT_FLAGS

NIGHTLY = '2026-12-12'
NIGHTLY_COMMIT = 'cb1dc3302d6e598161c726988f4a6257fe5f2a74'
NIGHTLY_MANIFEST_SIGNATURE_SHA256 = 'e0b7271674f0ba01f5931de3fa22aa9409211281e903bc30ed8935aff359694f'
DEFAULT_TOOLCHAIN = (Path(os.environ.get('RUSTUP_HOME', Path.home() / '.rustup')) /
                     'toolchains' / ('nightly-' + NIGHTLY + '-x86_64-unknown-linux-gnu'))
CONFIGURATION = dict(N_ARENA='2', EXTENDED_SIZE_CLASSES='false',
                     TRUSTED_CANARY_SAMPLE_RATE='8',
                     ADJACENT_CANARY_ALWAYS='true', ADJACENT_CANARY_SAMPLE_RATE='0',
                     TYPE_METADATA_REGION_SIZE='65536', FREE_SLABS_MIN_REUSE_DELAY='2',
                     FREE_SLABS_QUARANTINE_RANDOM_LENGTH='2', SLAB_QUARANTINE_RANDOM_LENGTH='1',
                     SLAB_QUARANTINE_QUEUE_LENGTH='1', SLAB_QUARANTINE_MIN_LENGTH='1',
                     GUARDED_SLOTS='8', GUARDED_QUARANTINE_LENGTH='2', GUARDED_SAMPLE_RATE='1',
                     REGION_QUARANTINE_RANDOM_LENGTH='2', REGION_QUARANTINE_QUEUE_LENGTH='2')
CHECKS = ['-Zmiri-strict-provenance', '-Zmiri-symbolic-alignment-check',
          '-Zmiri-recursive-validation', '-Zmiri-preemption-rate=1',
          '-Zmiri-backtrace=full', '-Zmiri-report-progress=1000000',
          '-Zmiri-max-extra-rounding-error']
POSITIVE_COMPLETION = (
    b'PASS real slab/type/sample/large/reference/mutex bookkeeping '
    b'under the modeled OS'
)


def file_sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def miri_environment(flags):
    return {'MIRIFLAGS': ' '.join((*flags, *RUST_LINT_FLAGS))}


def resume_report(out, expected):
    """Reuse only a complete, identical invocation with intact diagnostic logs."""
    path = out / 'miri-results.json'
    try:
        previous = json.loads(path.read_text())
    except (OSError, ValueError):
        previous = {}
    if previous.get('complete') is not True:
        path = out / 'miri-previous-complete.json'
        previous = json.loads(path.read_text())
    fields = ['format', 'date', 'configuration', 'scope', 'toolchain', 'checking_flags',
              'requested_seeds', 'requested_logging', 'requested_corpus_logging',
              'base_environment', 'input_hashes', 'rustc', 'miri', 'toolchain_hashes', 'full_traces']
    if previous.get('complete') is not True or any(previous.get(k) != expected[k] for k in fields):
        raise SystemExit('Cannot resume changed or incomplete Miri inputs/toolchain/options')
    profiles = previous.get('profiles', [])
    models = {p['model'] for p in profiles}
    if not models or len(models) != len(profiles) or not models <= {'stacked', 'tree'}:
        raise SystemExit('Cannot resume invalid Miri borrow-model records')
    labels = {'setup'} | {model + '-' + kind for model in models for kind in
              ['use-after-free', 'alias', 'data-race', 'trace-smoke', 'bookkeeping']}
    commands = previous.get('commands', [])
    if len(commands) != len(labels) or {c['label'] for c in commands} != labels:
        raise SystemExit('Cannot resume missing or repeated Miri commands')
    for item in commands:
        log = out / (item['label'] + '.log.gz')
        if (Path(item['log']) != log or item.get('passed') is not True or
                file_sha(log) != item.get('retained_log_sha256')):
            raise SystemExit('Cannot resume changed or failed Miri logs')
        diagnostic = item['expected_diagnostic']
        with gzip.open(log, 'rt', errors='replace') as stream:
            confirmed = diagnostic is None or any(diagnostic.lower() in line.lower() for line in stream)
        if ((diagnostic is None and item['returncode'] != 0) or
                (diagnostic is not None and (item['returncode'] == 0 or
                 not confirmed))):
            raise SystemExit('Cannot resume an unconfirmed Miri outcome')
    for profile in profiles:
        corpus = next(c for c in commands if c['label'] == profile['model'] + '-bookkeeping')
        trace = next(c for c in commands if c['label'] == profile['model'] + '-trace-smoke')
        flags = expected['checking_flags'] + (['-Zmiri-tree-borrows', '-Zmiri-tree-borrows-implicit-writes']
                if profile['model'] == 'tree' else [])
        flags += [f'-Zmiri-many-seeds=0..{expected["requested_seeds"]}', '-Zmiri-many-seeds-keep-going']
        if (profile.get('passed') is not True or profile['seeds'] != expected['requested_seeds'] or
                profile.get('flags') != flags):
            raise SystemExit('Cannot resume a changed or failed Miri profile')
        if (corpus['observed_positive_completion_lines'] != profile['seeds'] or
                trace['observed_positive_completion_lines'] != 1):
            raise SystemExit('Cannot resume incomplete Miri completion counts')
    # Keep the last complete invocation if this continuation is interrupted.
    if path.name == 'miri-results.json':
        backup = out / 'miri-previous-complete.json'
        shutil.copyfile(path, backup)
        if file_sha(path) != file_sha(backup):
            raise SystemExit('Failed to checkpoint completed Miri record')
    return previous


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--toolchain', default=os.environ.get('IRRALLOC_MIRI_TOOLCHAIN',
                        str(DEFAULT_TOOLCHAIN)))
    parser.add_argument('--output', default=str(ROOT / 'builds/miri'))
    parser.add_argument('--seeds', type=int, default=64,
                        help='Explore 0..N for both models (default 64, no finite exhaustive maximum exists)')
    parser.add_argument('--models', nargs='+', choices=['stacked', 'tree'], default=['stacked', 'tree'])
    parser.add_argument('--skip-canaries', action='store_true')
    parser.add_argument('--resume', action='store_true',
                        help='Reuse an identical complete invocation, checking source/tool/log hashes; partial commands rerun')
    parser.add_argument('--full-traces', action='store_true',
                        help='Retain the entire trace (potentially many GiB); otherwise retain prefix/tail and hash the full stream')
    parser.add_argument('--corpus-log-level', choices=['warn', 'miri=info', 'info', 'trace'], default='warn',
                        help='Trace is always tested on canaries and a positive smoke run; select bulk-corpus logging separately')
    args = parser.parse_args()
    if args.seeds <= 0:
        parser.error('Use a positive seed count')
    if len(set(args.models)) != len(args.models):
        parser.error('Choose each borrow model once')
    toolchain = Path(args.toolchain).resolve()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    cargo_home = out / 'cargo-home'
    cargo_home.mkdir(exist_ok=True)
    (cargo_home / 'config.toml').write_text(
        '[net]\noffline = true\n\n[source.crates-io]\n'
        'replace-with = "signed-rust-src-vendor"\n\n'
        '[source.signed-rust-src-vendor]\ndirectory = ' +
        json.dumps(str(toolchain / 'lib/rustlib/src/rust/library/vendor')) + '\n')
    manifest = ROOT / 'tests/miri/Cargo.toml'
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(('CONFIG_', 'MIRI_')) and k not in [
               'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER',
               'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP', 'CARGO_TARGET_DIR',
               'CARGO_BUILD_TARGET', 'CARGO_BUILD_RUSTFLAGS', 'CARGO_BUILD_RUSTC',
               'CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER',
               'MIRIFLAGS', 'MIRI', 'RUSTC_LOG', 'LD_PRELOAD']}
    env.update(PATH=str(toolchain / 'bin') + os.pathsep + env.get('PATH', ''),
               CARGO_HOME=str(cargo_home),
               CARGO_NET_OFFLINE='true', CARGO_BUILD_RUSTC_WRAPPER='',
               # cargo-miri must wrap its compiler directly. The target's
               # rustc lints are supplied through MIRIFLAGS instead.
               CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER='',
               MIRI_SYSROOT=str(out / 'sysroot'), MIRI_LOG='trace',
               RUST_BACKTRACE='full', MIRI_BACKTRACE='full',
               RUSTFLAGS='--cfg chacha20_backend="soft" --cfg poly1305_backend="soft" -Cdebug-assertions=yes '
                         '-Coverflow-checks=yes -Zub-checks=yes -Zstrict-init-checks=yes '
                         '-Zextra-const-ub-checks=yes -Zrandomize-layout=yes '
                         '-Zlayout-seed=20261016')
    env.update({'CONFIG_' + k: v for k, v in CONFIGURATION.items()})
    report = dict(format=1, date=NIGHTLY, configuration=CONFIGURATION,
                  scope='Real bookkeeping modules; interpreter-only OS/state/futex model, not the native allocator DSO',
                  toolchain=str(toolchain), checking_flags=CHECKS, requested_logging='trace',
                  requested_seeds=args.seeds, commands=[], profiles=[])
    report.update(complete=False, started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  full_traces=args.full_traces,
                  requested_corpus_logging=args.corpus_log_level,
                  base_environment={k: env[k] for k in [
                      'RUSTFLAGS', 'MIRI_SYSROOT', 'MIRI_LOG', 'MIRI_BACKTRACE',
                      'RUST_BACKTRACE', 'CARGO_NET_OFFLINE', 'CARGO_BUILD_RUSTC_WRAPPER',
                      'CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER']})
    sources = [ROOT / 'build.rs', ROOT / '.cargo/config.toml',
               ROOT / 'rust_lint_policy.py', Path(__file__).resolve()]
    sources += sorted((ROOT / 'src').glob('*.rs'))
    sources += sorted((ROOT / 'tests/miri').glob('*'))
    vendor = subprocess.check_output(['git', 'ls-files', '-z', 'vendor'], cwd=ROOT).decode().split('\0')
    sources += [ROOT / name for name in vendor if name and name != 'vendor/PATCHES.md']
    report['input_hashes'] = [dict(path=str(path.relative_to(ROOT)),
                                 sha256=hashlib.sha256(path.read_bytes()).hexdigest())
                             for path in sources if path.is_file()]

    def save():
        temporary = out / 'miri-results.json.tmp'
        temporary.write_text(json.dumps(report, indent=2) + '\n')
        temporary.replace(out / 'miri-results.json')

    def run(command, label, extra=None, expect_failure=None, *, expected_completions=None):
        command = list(map(str, command))
        prior = next((c for c in report['commands'] if c['label'] == label), None)
        if prior is not None:
            if (prior['command'] != command or prior['environment'] != (extra or {}) or
                    prior['expected_diagnostic'] != expect_failure):
                raise SystemExit('Cannot resume changed Miri command: ' + label)
            print('REUSE validated ' + label, flush=True)
            return prior
        start = time.monotonic()
        log = out / (label + '.log.gz')
        size = 0
        digest = hashlib.sha256()
        tail = b''
        prefix = b''
        pending = b''
        observed_passes = 0
        last_progress = start
        print('RUN ' + label, flush=True)
        report['running_label'] = label
        save()
        with gzip.open(log, 'wb', compresslevel=1) as stream:
            process = subprocess.Popen(command, cwd=ROOT, env={**env, **(extra or {})},
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            try:
                # read1 returns available diagnostics without waiting for 64 KiB,
                # so quiet multi-seed runs still report live progress.
                for chunk in iter(lambda: process.stdout.read1(65536), b''):
                    if args.full_traces:
                        stream.write(chunk)
                    digest.update(chunk)
                    size += len(chunk)
                    tail = (tail + chunk)[-1048576:]
                    if len(prefix) < 16384:
                        prefix = (prefix + chunk)[:16384]
                    lines = (pending + chunk).split(b'\n')
                    # Keep the start of the unfinished line. One extra byte
                    # distinguishes a complete marker from a longer line.
                    pending = lines.pop()[:len(POSITIVE_COMPLETION) + 1]
                    observed_passes += lines.count(POSITIVE_COMPLETION)
                    if time.monotonic() - last_progress >= 30:
                        print(f'PROGRESS {label}: {observed_passes} positive completion lines; {size} log bytes', flush=True)
                        last_progress = time.monotonic()
                code = process.wait(timeout=30)
                if not args.full_traces:
                    if size <= len(tail):
                        stream.write(tail)
                    else:
                        stream.write(prefix)
                        stream.write(b'\n[Intermediate trace omitted; full stream size/hash recorded in miri-results.json]\n')
                        stream.write(tail)
            finally:
                process.stdout.close()
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=30)
        passed = code == 0 if expect_failure is None else (
            code != 0 and expect_failure.lower() in tail.decode(errors='replace').lower())
        completion_matches = expected_completions is None or observed_passes == expected_completions
        passed = passed and completion_matches
        result = dict(label=label, command=command, environment=extra or {}, returncode=code,
                      passed=passed, expected_diagnostic=expect_failure,
                      seconds=time.monotonic() - start, log=str(log),
                      trace_stream_bytes=size, trace_stream_sha256=digest.hexdigest(),
                      observed_positive_completion_lines=observed_passes,
                      trace_retention='full' if args.full_traces else 'first 16 KiB and last 1 MiB',
                      prefix=prefix.decode(errors='replace'), tail=tail[-32768:].decode(errors='replace'))
        result['retained_log_sha256'] = file_sha(log)
        report['commands'].append(result)
        report.pop('running_label', None)
        save()
        print(('PASS ' if passed else 'FAIL ') + label + ' (' + str(code) + ')', flush=True)
        if not passed:
            if not completion_matches:
                raise SystemExit(f'{label}: expected {expected_completions} positive completions, '
                                 f'observed {observed_passes}\n{result["tail"]}')
            raise SystemExit(result['tail'])
        return result

    for executable in ['rustc', 'cargo', 'cargo-miri']:
        if not (toolchain / 'bin' / executable).is_file():
            raise SystemExit('Missing pinned Miri tool: ' + str(toolchain / 'bin' / executable))
    report['rustc'] = subprocess.check_output([toolchain / 'bin/rustc', '-Vv'], env=env, text=True)
    if 'commit-hash: ' + NIGHTLY_COMMIT + '\n' not in report['rustc']:
        raise SystemExit('Select the documented nightly-' + NIGHTLY + ' toolchain')
    report['miri'] = subprocess.check_output([toolchain / 'bin/cargo', 'miri', '--version'], env=env, text=True)
    report['toolchain_hashes'] = {name: hashlib.sha256((toolchain / 'bin' / name).read_bytes()).hexdigest()
                                 for name in ['rustc', 'cargo', 'miri', 'cargo-miri']}
    if args.resume:
        report = resume_report(out, report)
        report['complete'] = False
        report.setdefault('resumed_utc', []).append(datetime.datetime.now(datetime.timezone.utc).isoformat())
    save()
    # Setup is offline: the matching signed rust-src includes its own std vendor
    # graph. None of those tooling crates enters the allocator/harness graph.
    run([toolchain / 'bin/cargo', 'miri', 'setup', '-vv'], 'setup', {'MIRI_LOG': ''})
    base = [toolchain / 'bin/cargo', 'miri', 'run', '--frozen', '--manifest-path', manifest,
            '--profile', 'miri', '--target', 'x86_64-unknown-linux-gnu',
            '--target-dir', out / 'rust', '-vv']
    # Check every selected model before starting any expensive positive corpus.
    if not args.skip_canaries:
        for model in args.models:
            flags = CHECKS + (['-Zmiri-tree-borrows', '-Zmiri-tree-borrows-implicit-writes'] if model == 'tree' else [])
            for mode, diagnostic in [('use-after-free', 'has been freed'),
                                     ('alias', 'Undefined Behavior'), ('data-race', 'Data race')]:
                run([*base, '--bin', 'checker-probes', '--', mode], model + '-' + mode,
                    miri_environment([*flags, '-Zmiri-seed=0']), diagnostic)
    for model in args.models:
        flags = CHECKS + (['-Zmiri-tree-borrows', '-Zmiri-tree-borrows-implicit-writes'] if model == 'tree' else [])
        run([*base, '--bin', 'allocator-model', '--', 'trace-smoke'], model + '-trace-smoke',
            miri_environment([*flags, '-Zmiri-seed=0']), expected_completions=1)
        selected = flags + [f'-Zmiri-many-seeds=0..{args.seeds}', '-Zmiri-many-seeds-keep-going']
        result = run([*base, '--bin', 'allocator-model'], model + '-bookkeeping',
                     {**miri_environment(selected), 'MIRI_LOG': args.corpus_log_level},
                     expected_completions=args.seeds)
        profile = dict(model=model, seeds=args.seeds, flags=selected, passed=result['passed'])
        prior = next((p for p in report['profiles'] if p['model'] == model), None)
        if prior is None:
            report['profiles'].append(profile)
        elif prior != profile:
            raise SystemExit('Cannot resume changed Miri profile: ' + model)
        save()
    for item in report['input_hashes']:
        if hashlib.sha256((ROOT / item['path']).read_bytes()).hexdigest() != item['sha256']:
            raise SystemExit('Miri input changed during execution: ' + item['path'])
    report.update(complete=True, finished_utc=datetime.datetime.now(datetime.timezone.utc).isoformat())
    save()
    print('Completed Miri: ' + str(len(report['profiles'])) + ' borrow models; ' + str(out / 'miri-results.json'), flush=True)


if __name__ == '__main__':
    main()
