#!/usr/bin/env python3
"""Require conditional Rust CFI dispatch in a test-only full-LTO allocator DSO."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from full_lto import convert_archive, inspect_link, prepare_link
from hardening import configuration_environment
from toolchain import command_tools
from process_policy import limit_core_dumps

PREFIX = 'irralloc_cfi_fixture_'
TERMINAL = 'Rust CFI indirect dispatch completed'


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def function_ir(text):
    match = re.search(r'^define [^\n]*@' + PREFIX + r'invoke\([^\n]*\n.*?^}', text, re.M | re.S)
    if not match:
        raise SystemExit('Rust dispatch definition missing from LTO IR')
    return match[0]


def guarded_dispatch(body):
    """Find a conditional guard dominating the indirect call and trapping on failure."""
    blocks = {}
    current = None
    for line in body.splitlines()[1:]:
        label = re.match(r'^([-\w.$]+):', line)
        if label:
            current = label[1]
            blocks[current] = []
        elif current is not None:
            blocks[current].append(line)
    edges = {}
    calls = set()
    traps = set()
    guards = {}
    for label, lines in blocks.items():
        text = '\n'.join(lines)
        branch = re.search(r'br i1 [^,]+, label %([-\w.$]+), label %([-\w.$]+)', text)
        jump = re.search(r'br label %([-\w.$]+)', text)
        edges[label] = list(branch.groups()) if branch else [jump[1]] if jump else []
        if branch:
            guards[label] = branch.groups()
        if re.search(r'\bcall\b[^\n]* %[-\w.$]+\(', text):
            calls.add(label)
        if '@llvm.trap(' in text or '@llvm.ubsantrap(' in text:
            traps.add(label)

    def reachable(start, targets, forbidden=None):
        pending, seen = [start], set()
        while pending:
            item = pending.pop()
            if item == forbidden or item in seen:
                continue
            if item in targets:
                return True
            seen.add(item)
            pending.extend(edges.get(item, []))
        return False

    if not blocks or not calls or not traps:
        return False
    entry = next(iter(blocks))
    if not reachable(entry, calls):
        return False
    return any(reachable(entry, {guard}) and not reachable(entry, calls, guard) and
               ((reachable(a, calls) and not reachable(a, traps) and
                 reachable(b, traps) and not reachable(b, calls)) or
                (reachable(b, calls) and not reachable(b, traps) and
                 reachable(a, traps) and not reachable(a, calls)))
               for guard, (a, b) in guards.items())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    parser.add_argument('--output')
    args = parser.parse_args()
    build = Path(args.build_dir).resolve()
    out = Path(args.output).resolve() if args.output else build / 'rust-cfi-dispatch'
    out.mkdir(parents=True, exist_ok=True)
    report = out / 'rust-cfi-results.json'
    report.unlink(missing_ok=True)
    limit_core_dumps()
    configuration = json.loads((build / 'configuration.json').read_text())
    env = {k: v for k, v in os.environ.items()
           if k not in ('LD_PRELOAD', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')}
    env['IRRALLOC_CXX_STDLIB'] = json.loads((build / 'toolchain.json').read_text())['cxx_standard_library']
    env = configuration_environment(env, configuration)
    env.update(CARGO_NET_OFFLINE='true', RUSTC_BOOTSTRAP='1')
    complete = json.loads((build / 'build-complete.json').read_text())
    if not complete.get('complete') or complete.get('lto') != 'deferred-full':
        raise SystemExit('A completed full-LTO allocator build is required')
    source = json.loads((build / 'build-source.json').read_text())
    if not all(sha(ROOT / p) == digest for p, digest in source['sha256'].items()):
        raise SystemExit('Allocator build inputs differ from current source')
    archive_record = json.loads((build / 'full-lto/conversion.json').read_text())
    if not archive_record.get('complete') or sha(archive_record['output']) != archive_record['output_sha256']:
        raise SystemExit('Allocator conversion is incomplete or changed')
    flags = json.loads((build / 'hardening.json').read_text())['rust_flags']
    original = build / 'libirralloc.so'
    original_sha = sha(original)
    original_lto = json.loads((build / 'full-lto.json').read_text())
    private = build / 'libirralloc.test.so'
    linked = private if private.is_file() else original
    if (not original_lto.get('complete') or sha(linked) != original_lto['binary_sha256']
            or sha(original_lto['module']) != original_lto['sha256']):
        raise SystemExit('Allocator linked binary or module changed')
    record = dict(complete=False, build_source=source, configuration=configuration,
                  allocator_sha256=original_sha, checks=[], variants=[], commands=[],
                  sources={str(p.relative_to(ROOT)): sha(p) for p in
                           [Path(__file__), ROOT / 'tests/rust_cfi_dispatch.rs',
                            ROOT / 'tests/rust_cfi_dispatch.c']})

    def save(destination):
        temporary = destination.with_suffix('.json.tmp')
        temporary.write_text(json.dumps(record, indent=2) + '\n')
        temporary.replace(destination)

    def check(label, passed):
        record['checks'].append(dict(label=label, passed=passed))
        save(out / 'rust-cfi-progress.json')
        if not passed:
            raise SystemExit('FAIL ' + label)
        print('PASS ' + label, flush=True)

    def run(command, expected=0, extra=None):
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env={**env, **(extra or {})},
                                capture_output=True, text=True, timeout=180)
        record['commands'].append(dict(command=command, expected=expected, returncode=result.returncode,
                                       stdout=result.stdout, stderr=result.stderr, environment=extra or {}))
        save(out / 'rust-cfi-progress.json')
        if result.returncode != expected:
            raise SystemExit(str(command) + '\n' + result.stdout + result.stderr)
        return result.stdout

    def exports(path):
        return set(line.split()[-1] for line in
                   run(['llvm-nm', '-D', '--defined-only', path]).splitlines() if line.split())

    original_exports = exports(original)
    for retained in (True, False):
        variant = 'retained' if retained else 'no-targets'
        work = out / variant
        work.mkdir(exist_ok=True)
        obj = work / 'fixture.o'
        run([env['RUSTC'], '--edition=2024', '--crate-name', 'irralloc_cfi_fixture',
             '--crate-type=rlib', '--emit=obj', *flags, '-D', 'warnings',
             '--check-cfg', 'cfg(irralloc_cfi_no_targets)',
             *([] if retained else ['--cfg', 'irralloc_cfi_no_targets']),
             ROOT / 'tests/rust_cfi_dispatch.rs', '-o', obj])
        # Emit only this module's deferred object. Core references resolve to
        # the allocator's already instrumented sysroot; no panic handler or
        # duplicate core/compiler_builtins implementation is linked here.
        thin = work / 'fixture.a'
        thin.unlink(missing_ok=True)
        run(['llvm-ar', 'rcsD', thin, obj])
        converted = convert_archive(thin, work / 'full-lto', env)
        library = work / 'libirralloc-cfi.so'
        export_map = work / 'exports.map'
        export_map.write_text((ROOT / 'native/exports.map').read_text().replace(
            'global:', 'global:\n  ' + PREFIX + '*;'))
        command = next(r['command'] for r in json.loads((build / 'build-results.json').read_text())
                       if '-shared' in r['command']).copy()
        command[command.index('-o') + 1] = str(library)
        command = ['-Wl,--version-script=' + str(export_map) if arg.startswith('-Wl,--version-script=')
                   else arg for arg in command]
        command += ['-Wl,--whole-archive', str(converted), '-Wl,--no-whole-archive']
        link = prepare_link(library)
        run(command)
        lto = inspect_link(library, env, ('malloc', 'irralloc_malloc', PREFIX + 'invoke'), link=link)
        preopt = work / 'preopt.ll'
        run(['llvm-dis', str(library) + '.0.0.preopt.bc', '-o', preopt])
        before = function_ir(preopt.read_text())
        after = function_ir(Path(str(library) + '.lto.ll').read_text())
        assembly = run(['llvm-objdump', '-d', '--no-show-raw-insn',
                        '--disassemble-symbols=' + PREFIX + 'invoke', library])
        (work / 'invoke.asm.txt').write_text(assembly)
        check('fixture enters LTO with a Rust type-test intrinsic: ' + variant,
              '@llvm.type.test(' in before)
        if retained:
            check('Rust conditional trap guard dominates surviving indirect call', guarded_dispatch(after))
        client = work / 'client'
        # PIE uses the DSO's canonical callback addresses, rather than a
        # non-PIE executable's PLT stubs outside the DSO's CFI target set.
        run([env['CC'], '-std=c23', '-O2', '-fPIE', '-pie', '-fno-builtin', '-Weverything', '-Werror',
             '-Wno-pre-c11-compat', ROOT / 'tests/rust_cfi_dispatch.c',
             library, '-Wl,-rpath,' + str(work), '-o', client])
        outcomes = {}
        for mode in ('good', 'other', 'wrong') if retained else ('good',):
            expected = 0 if retained and mode != 'wrong' else -signal.SIGILL
            stdout = run([client], expected, {'IRRALLOC_CFI_MODE': mode})
            outcomes[mode] = dict(returncode=expected, stdout=stdout)
            wanted = 'targets-ok\n' + ('returned-' + ('42' if mode == 'good' else '44') + '\n'
                                       if expected == 0 else '')
            check('Rust dispatch outcome ' + mode + ': ' + variant, stdout == wanted)
        actual_exports = exports(library)
        check('test-only symbols preserve the allocator export set: ' + variant,
              original_exports <= actual_exports and all(n.startswith(PREFIX)
              for n in actual_exports - original_exports))
        conversion = json.loads((work / 'full-lto/conversion.json').read_text())
        check('fixture binary and conversion provenance: ' + variant,
              conversion.get('complete') is True and conversion['input_sha256'] == sha(thin)
              and conversion['output_sha256'] == sha(converted) and conversion['members']
              and all(m['type_attachments_preserved'] and m['protection_flags_preserved']
                      and m['protection_intrinsics_preserved'] for m in conversion['members'])
              and lto['binary_sha256'] == sha(library) and lto['sha256'] == sha(lto['module']))
        record['variants'].append(dict(retained=retained, lto=lto, before_ir=before, after_ir=after,
            conditional_guard=guarded_dispatch(after), assembly=assembly, outcomes=outcomes,
            library_sha256=sha(library), client_sha256=sha(client),
            conversion=conversion))
    check('production allocator binary unchanged', sha(original) == original_sha)
    check(TERMINAL, True)
    record['complete'] = True
    save(report)
    print(str(len(record['checks'])) + ' Rust CFI checks passed; ' + str(report))


if __name__ == '__main__':
    main()
