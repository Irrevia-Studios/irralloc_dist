#!/usr/bin/env python3
"""Exercise LTO provenance, metadata, summary and bounded-unit invariants."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from validation import require
from full_lto import (check_link_freshness, convert_archive, expanded, inspect_link,
                      prepare_link, protection_calls, register_zeroing, routing_registry, summary_flags, types)
from toolchain import configure_tools, command_tools


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    configure_tools(env)
    checks, commands = [], []

    def run(command, expected=0):
        command = command_tools(command, env)
        result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=180)
        commands.append(dict(command=command, returncode=result.returncode,
                             stdout=result.stdout, stderr=result.stderr))
        require(result.returncode == expected, result.stderr)
        return result

    def rejected(action, diagnostic):
        try:
            action()
        except SystemExit as error:
            require(diagnostic in str(error), str(error))
        else:
            raise AssertionError('Expected rejection: ' + diagnostic)

    literal = '!{i64 0, !"identifier!12\\22quoted\\22"}'
    require(expanded(literal, {'12': '!{i64 99}'}) == literal, "Validation failed: expanded(literal, {'12': '!{i64 99}'}) == literal")
    checks.append(dict(label='metadata references inside strings remain literal', passed=True))
    quoted = 'define i32 @"space name"() !type !0 {\n  ret i32 7\n}\n!0 = !{i64 0, !"sig!12"}\n'
    require(types(quoted, True) == {('space name', '!{i64 0, !"sig!12"}')}, 'Validation failed: types(quoted, True) == {(\'space name\', \'!{i64 0, !"sig!12"}\')}')
    checks.append(dict(label='quoted owner names retain their type attachments', passed=True))
    zeroed = quoted.replace('() !type', '() #0 !type') + 'attributes #0 = { "zero-call-used-regs"="used" }\n'
    require(register_zeroing(zeroed)['definitions'] == 1, 'Register-clearing definition missing')
    rejected(lambda: register_zeroing(quoted), 'Missing zero-call-used-regs=used')
    rejected(lambda: register_zeroing(zeroed.replace('="used"', '="skip"')),
             'Missing zero-call-used-regs=used')
    require(register_zeroing('declare void @external()\n')['definitions'] == 0,
            'External declarations must not count as definitions')
    rejected(lambda: register_zeroing(quoted.replace('@"space name"', '@.cfi.jumptable'),
                                     allow_cfi_jump_tables=True),
             'Missing zero-call-used-regs=used')
    table = ('define private void @.cfi.jumptable() #0 {\nentry:\n'
             '  call void asm sideeffect "endbr64\\0Ajmp ${0:c}@plt\\0A.balign 16, 0xcc\\0A", "s"(ptr @target)\n'
             '  unreachable\n}\nattributes #0 = { naked nocf_check noinline nounwind }\n')
    require(register_zeroing(table, allow_cfi_jump_tables=True)['nonreturning_cfi_jump_tables'] == 1,
            'Generated jump-only CFI table not recognized')
    rejected(lambda: register_zeroing(table.replace('jmp ${0:c}@plt', 'ret'),
                                     allow_cfi_jump_tables=True),
             'Missing zero-call-used-regs=used')
    checks.append(dict(label='register-clearing checks reject missing or weakened policies', passed=True))
    guards = '''define void @guard(ptr %target) !type !0 {
entry:
  %ok = call i1 @llvm.type.test(ptr %target, metadata !"sig!12")
  br i1 %ok, label %done, label %bad
bad:
  call void @llvm.trap()
  unreachable
done:
  ret void
}
declare i1 @llvm.type.test(ptr, metadata)
declare void @llvm.trap()
!0 = !{i64 0, !"sig!12"}
'''
    require(dict(protection_calls(guards)['guard']) == {'type.test': 1, 'trap': 1}, "Validation failed: dict(protection_calls(guards)['guard']) == {'type.test': 1, 'trap': 1}")
    require(not protection_calls('declare i1 @llvm.type.test(ptr, metadata)\n'), "Validation failed: not protection_calls('declare i1 @llvm.type.test(ptr, metadata)\\n')")
    checks.append(dict(label='protection counts include instructions and exclude declarations', passed=True))
    registry = guards + '!cfi.functions = !{!1, !1}\n!1 = !{!"guard", i8 0, i64 1, !0}\n'
    require(routing_registry(registry, types(registry)) == dict(named_registries=1, entries=2, unique_entries=1), 'Validation failed: routing_registry(registry, types(registry)) == dict(named_registries=1, entries=2, unique_entries=1)')
    rejected(lambda: routing_registry(registry.replace('!"guard",', '!"unrepresented",'), types(registry)),
             'not represented by owner type attachments')
    checks.append(dict(label='routing operands are counted and unrepresented type data is rejected', passed=True))
    require(summary_flags('<FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>\n<FLAGS op0=8/>\n</FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>') == 8, "Validation failed: summary_flags('<FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>\\n<FLAGS op0=8/>\\n</FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>') == 8")
    rejected(lambda: summary_flags('<FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>\n<FLAGS op0=0/>\n</FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>'),
             'lacks the split-LTO-unit')
    checks.append(dict(label='summary requires the actual split-unit flag', passed=True))

    def assemble(name, text):
        source, binary = out / (name + '.ll'), out / (name + '.bc')
        source.write_text(text)
        run(['llvm-as', source, '-o', binary])
        return binary

    def archive(name, parts):
        member = out / (name + '.o')
        run(['llvm-cat', '-b', *parts, '-o', member])
        result = out / (name + '.a')
        result.unlink(missing_ok=True)
        run(['llvm-ar', 'rcsD', result, member])
        return result

    base_flags = '!llvm.module.flags = !{!10, !11, !13}\n!10 = !{i32 4, !"cf-protection-branch", i32 1}\n!11 = !{i32 1, !"ThinLTO", i32 0}\n!13 = !{i32 1, !"EnableSplitLTOUnit", i32 1}\n'
    data_only = assemble('profile-version', '@__llvm_profile_raw_version = constant i64 1\n'
                         '!llvm.module.flags = !{!0}\n!0 = !{i32 1, !"EnableSplitLTOUnit", i32 1}\n')
    converted_data = convert_archive(archive('profile-version', [data_only]),
                                     out / 'profile-version-conversion', env.copy())
    data_record = json.loads((converted_data.parent / 'conversion.json').read_text())['members'][0]
    require(data_record['added_full_lto_mode'] and data_record['summary_flags'] & 8,
            'Data-only profiling member lacks an explicit regular full-LTO summary')
    checks.append(dict(label='data-only profiling member gets a regular full-LTO summary', passed=True))
    # Identical ODR definitions coalesce legally. Their duplicated declarations
    # and guards must not be summed as if both implementations survived the link.
    odr = guards.replace('define void @guard', 'define linkonce_odr void @guard') + base_flags
    odr += '@llvm.used = appending global [1 x ptr] [ptr @guard], section "llvm.metadata"\n'
    odr += '!cfi.functions = !{!12}\n!12 = !{!"guard", i8 0, i64 1, !0}\n'
    a, b = assemble('odr-a', odr), assemble('odr-b', odr)
    converted = convert_archive(archive('odr', [a, b]), out / 'odr-conversion', env.copy())
    record = json.loads((converted.parent / 'conversion.json').read_text())['members'][0]
    require(record['units'] == 2 and record['routing']['entries'] >= 1, "Validation failed: record['units'] == 2 and record['routing']['entries'] >= 1")
    require(record['routing']['unique_entries'] == 1 and record['summary_flags'] & 8, "Validation failed: record['routing']['unique_entries'] == 1 and record['summary_flags'] & 8")
    require(record['input_protection_calls_preserved'] is True, "Validation failed: record['input_protection_calls_preserved'] is True")
    require(record['register_zeroing']['definitions'] == 1,
            'Converted guard lacks register clearing')
    checks.append(dict(label='real split conversion preserves coalesced guards and routing types', passed=True))

    # Exercise the backend, not just attribute text: integer, SSE and x87
    # results, register/hidden-pointer aggregate returns, tail calls and the
    # caller's callee-saved registers must remain valid after full LTO.
    abi_header = '''#include <stdint.h>
struct pair { uint64_t a, b; };
struct mixed { uint64_t a; double b; };
struct big { uint64_t a, b, c, d; };
typedef float vector4 __attribute__((vector_size(16)));
uint64_t scalar(uint64_t a, uint64_t b);
double floating(double a, double b);
long double extended(long double a, long double b);
struct pair paired(uint64_t a, uint64_t b);
struct mixed combined(uint64_t a, double b);
struct big indirect(uint64_t a);
vector4 vector_result(vector4 a);
uint64_t forwarding(uint64_t a, uint64_t b);
'''
    abi_provider = out / 'zeroing-abi-provider.c'
    abi_provider.write_text(abi_header + '''
__attribute__((noinline)) uint64_t scalar(uint64_t a, uint64_t b) { return a * 3 ^ b; }
double floating(double a, double b) { return a + b; }
long double extended(long double a, long double b) { return a * b + 1; }
struct pair paired(uint64_t a, uint64_t b) { return (struct pair){a + 1, b ^ 42}; }
struct mixed combined(uint64_t a, double b) { return (struct mixed){a ^ 42, b + 0.5}; }
struct big indirect(uint64_t a) { return (struct big){a, a + 1, a + 2, a + 3}; }
vector4 vector_result(vector4 a) { return a + (vector4){1, 2, 3, 4}; }
uint64_t forwarding(uint64_t a, uint64_t b) { return scalar(a, b); }
''')
    abi_client = out / 'zeroing-abi-client.c'
    abi_client.write_text(abi_header + '''#include <assert.h>
int main(void) {
    register uint64_t bx __asm__("rbx") = 11;
    register uint64_t bp __asm__("rbp") = 22;
    register uint64_t r12 __asm__("r12") = 33;
    register uint64_t r13 __asm__("r13") = 44;
    register uint64_t r14 __asm__("r14") = 55;
    register uint64_t r15 __asm__("r15") = 66;
    __asm__ volatile("" : "+r"(bx), "+r"(bp), "+r"(r12), "+r"(r13), "+r"(r14), "+r"(r15));
    for (uint64_t a = 0; a < 1000; ++a) {
        uint64_t b = UINT64_MAX - a;
        assert(scalar(a, b) == (a * 3 ^ b));
        assert(forwarding(a, b) == (a * 3 ^ b));
        assert(floating(7.5, 1.25) == 8.75);
        assert(extended(2.0L, 3.0L) == 7.0L);
        struct pair p = paired(a, b);
        assert(p.a == a + 1 && p.b == (b ^ 42));
        struct mixed m = combined(a, 2.0);
        assert(m.a == (a ^ 42) && m.b == 2.5);
        struct big s = indirect(a);
        assert(s.a == a && s.b == a + 1 && s.c == a + 2 && s.d == a + 3);
        vector4 v = vector_result((vector4){2, 3, 4, 5});
        assert(v[0] == 3 && v[1] == 5 && v[2] == 7 && v[3] == 9);
    }
    __asm__ volatile("" : "+r"(bx), "+r"(bp), "+r"(r12), "+r"(r13), "+r"(r14), "+r"(r15));
    assert(bx == 11 && bp == 22 && r12 == 33 && r13 == 44 && r14 == 55 && r15 == 66);
    return 0;
}
''')
    abi_bc, abi_archive = out / 'zeroing-abi.bc', out / 'zeroing-abi.a'
    run([env['CC'], '-std=c17', '-O2', '-Wall', '-Wextra', '-Werror', '-fPIC', '-flto=full',
         '-emit-llvm', '-c', abi_provider, '-o', abi_bc])
    abi_archive.unlink(missing_ok=True)
    run(['llvm-ar', 'rcsD', abi_archive, abi_bc])
    converted_abi = convert_archive(abi_archive, out / 'zeroing-abi-conversion', env.copy())
    abi_library = out / 'zeroing-abi.so'
    abi_plan = prepare_link(abi_library)
    run([env['CC'], '-shared', '-fPIC', '-fuse-ld=lld', '-flto=full', '-Wl,--save-temps',
         '-Wl,--whole-archive', converted_abi, '-Wl,--no-whole-archive', '-o', abi_library])
    inspect_link(abi_library, env, ('scalar', 'extended', 'indirect', 'forwarding'),
                 link=abi_plan, require_register_zeroing=True)
    clearing_assembly = run(['llvm-objdump', '-d', '--no-show-raw-insn',
                            '--disassemble-symbols=scalar', abi_library]).stdout
    require(re.search(r'xor[lq]\s+%edi, %edi', clearing_assembly) is not None and
            re.search(r'xor[lq]\s+%esi, %esi', clearing_assembly) is not None,
            'Backend did not clear the used scalar argument registers')
    abi_executable = out / 'zeroing-abi-client'
    run([env['CC'], '-std=c17', '-O2', '-fomit-frame-pointer', '-Wall', '-Wextra', '-Werror',
         abi_client, abi_library, '-Wl,-rpath,' + str(out), '-o', abi_executable])
    run([abi_executable])
    checks.append(dict(label='full-LTO register clearing preserves scalar/vector/aggregate returns, tail calls and callee-saved registers', passed=True))

    plain = []
    for index in range(9):
        plain.append(assemble('part-' + str(index), 'define i32 @part' + str(index) + '() { ret i32 ' + str(index) + ' }\n' + base_flags))
    eight = convert_archive(archive('eight', plain[:8]), out / 'eight-conversion', env.copy())
    require(json.loads((eight.parent / 'conversion.json').read_text())['members'][0]['units'] == 8, "Validation failed: json.loads((eight.parent / 'conversion.json').read_text())['members'][0]['units'] == 8")
    checks.append(dict(label='exactly eight split units are accepted', passed=True))
    rejected(lambda: convert_archive(archive('nine', plain), out / 'nine-conversion', env.copy()),
             'unit count above 8')
    require(not (out / 'nine-conversion/conversion.json').exists(), "Validation failed: not (out / 'nine-conversion/conversion.json').exists()")
    checks.append(dict(label='a ninth split unit is rejected without completion', passed=True))

    left = assemble('flags-left', 'define void @left() { ret void }\n!llvm.module.flags = !{!0}\n!0 = !{i32 2, !"cf-protection-branch", i32 1}\n')
    right = assemble('flags-right', 'define void @right() { ret void }\n!llvm.module.flags = !{!0}\n!0 = !{i32 2, !"cf-protection-branch", i32 0}\n')
    rejected(lambda: convert_archive(archive('flags-conflict', [left, right]), out / 'flags-conflict-conversion', env.copy()),
             'changed input module flags')
    checks.append(dict(label='warning-merge flags cannot silently lose an input value', passed=True))

    weak = assemble('weak-guard', guards.replace('define void @guard', 'define weak void @guard') + base_flags)
    strong = assemble('strong-guard', 'define void @guard(ptr %target) !type !0 { ret void }\n!0 = !{i64 0, !"sig!12"}\n' + base_flags)
    rejected(lambda: convert_archive(archive('lost-guard', [weak, strong]), out / 'lost-guard-conversion', env.copy()),
             'lost protection intrinsic calls')
    checks.append(dict(label='a stronger definition cannot silently discard an input guard', passed=True))

    target = out / 'fresh.so'
    stale = Path(str(target) + '.0.4.opt.bc')
    target.write_bytes(b'old binary')
    stale.write_bytes(b'old optimized module')
    plan = prepare_link(target)
    require(not stale.exists() and not target.exists(), 'Validation failed: not stale.exists() and not target.exists()')
    c = out / 'plain.c'
    c.write_text('int unrelated(void) { return 7; }\n')
    run([env['CC'], '-shared', '-fPIC', c, '-o', target])
    rejected(lambda: inspect_link(target, env, link=plan), 'did not produce')
    checks.append(dict(label='a successful link without fresh saved IR cannot use stale evidence', passed=True))
    stale.write_bytes(b'reinserted old module')
    os.utime(stale, ns=(plan['started_ns'] - 1_000_000_000,) * 2)
    rejected(lambda: inspect_link(target, env, link=plan), 'predates the current link')
    checks.append(dict(label='an explicitly old module timestamp is rejected', passed=True))

    with patch('time.time_ns', return_value=time.time_ns() + 60_000_000_000):
        plan = prepare_link(target)
    require(plan['started_ns'] == Path(plan['anchor']).stat().st_mtime_ns, "Validation failed: plan['started_ns'] == Path(plan['anchor']).stat().st_mtime_ns")
    target.write_bytes(b'controlled binary')
    stale.write_bytes(b'controlled module')
    check_link_freshness(target, plan)
    checks.append(dict(label='link freshness uses filesystem time despite a wall-clock jump', passed=True))

    named = assemble('named', quoted + '!llvm.module.flags = !{!1}\n!1 = !{i32 1, !"ThinLTO", i32 0}\n')
    plan = prepare_link(target)
    run([env['CC'], '-shared', '-fPIC', '-flto=full', '-Wl,--save-temps', named, '-o', target])
    proof = inspect_link(target, env, ('space name',), link=plan)
    require(proof['link_freshness']['module_mtime_ns'] >= plan['started_ns'], "Validation failed: proof['link_freshness']['module_mtime_ns'] >= plan['started_ns']")
    checks.append(dict(label='fresh full link accepts quoted required definitions', passed=True))

    checks.append(dict(label='full-LTO invariant checks completed', passed=True))
    report = dict(complete=True,
        sources={name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest()
                 for name in ['full_lto.py', 'tests/full_lto_invariants_check.py']},
        checks=checks, commands=commands)
    (out / 'invariants-results.json').write_text(json.dumps(report, indent=2) + '\n')
    print(str(len(checks)) + ' full-LTO invariant checks passed')


if __name__ == '__main__':
    main()
