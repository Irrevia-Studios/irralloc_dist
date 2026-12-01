"""Recombine deferred Rust LTO units for one full native/Rust final link."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
from collections import Counter

from toolchain import command_tools, configure_tools
from process_policy import build_timeout, decoded_output

SYMBOL = r'@(?:"(?:[^"\\]|\\.)*"|[-a-zA-Z$._0-9]+)'
STRING = r'"(?:[^"\\]|\\.)*"'
TOKENS = re.compile(STRING + r'|!(\d+)\b')
PROTECTION_INTRINSICS = r'@llvm\.(type\.test|type\.checked\.load|trap|ubsantrap)(?:[.\w]*)\('
MAX_UNITS = 8


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def metadata(text):
    return dict(re.findall(r'^!(\d+) = (.+)$', text, re.M))


def expanded(value, nodes, seen=()):
    def replace(match):
        key = match[1]
        if key is None:
            return match[0]
        if key in seen or key not in nodes:
            raise SystemExit('Unsupported recursive/missing LTO type metadata: ' + key)
        return expanded(nodes[key], nodes, (*seen, key))
    return TOKENS.sub(replace, value)


def symbol_name(value):
    value = value.removeprefix('@')
    if value.startswith('"'):
        pieces = re.split(r'(\\[0-9a-fA-F]{2})', value[1:-1])
        raw = b''.join(bytes.fromhex(p[1:]) if re.fullmatch(r'\\[0-9a-fA-F]{2}', p)
                       else p.encode() for p in pieces)
        return raw.decode('utf-8', 'surrogateescape')
    return value


def register_zeroing(text, *, allow_cfi_jump_tables=False):
    """Require the backend's register-clearing policy on every definition."""
    groups = dict(re.findall(r'^attributes #(\d+) = \{(.*)\}$', text, re.M))
    definitions = []
    jump_tables = 0
    for body in re.findall(r'^define [^\n]*\{\n.*?^}', text, re.M | re.S):
        line = body.splitlines()[0]
        owner = symbol_name(re.search(SYMBOL, line)[0])
        attributes = line + ' ' + ' '.join(groups.get(key, '') for key in
            re.findall(r'#(\d+)\b', re.sub(STRING, '""', line)))
        # LowerTypeTests creates naked assembly jump tables after input
        # attributes were added. These contain jumps, not function returns.
        if allow_cfi_jump_tables and re.fullmatch(r'\.cfi\.jumptable(?:\.\d+)?', owner):
            instructions = body.splitlines()[1:]
            jump = (r'  call void asm sideeffect "endbr64\\0Ajmp \$\{0:c\}@plt\\0A'
                    r'\.balign 16, 0xcc\\0A", "s"\(ptr ' + SYMBOL + r'\)')
            if (line.startswith('define private void ') and ' naked ' in attributes
                    and instructions[:1] == ['entry:']
                    and instructions[-2:] == ['  unreachable', '}']
                    and len(instructions) > 3
                    and all(re.fullmatch(jump, item) for item in instructions[1:-2])):
                jump_tables += 1
                continue
        if re.findall(r'"zero-call-used-regs"="([^"]*)"', attributes) != ['used']:
            raise SystemExit('Missing zero-call-used-regs=used on definition: ' + owner)
        definitions.append(owner)
    return dict(policy='used', definitions=len(definitions), all_definitions_covered=True,
                nonreturning_cfi_jump_tables=jump_tables)


def types(text, definitions_only=False):
    nodes = metadata(text)
    result = set()
    for line in text.splitlines():
        if definitions_only and not (line.startswith('define ') or line.startswith('@')):
            continue
        attachments = re.findall(r'!type !(\d+)\b', re.sub(STRING, '""', line))
        if not attachments:
            continue
        owner = re.search(SYMBOL, line)
        if owner is None:
            raise SystemExit('Missing owner of LTO type attachment')
        result.update((symbol_name(owner[0]), expanded(nodes[key], nodes)) for key in attachments)
    return result


def flags(text):
    nodes = metadata(text)
    match = re.search(r'^!llvm.module.flags = (.+)$', text, re.M)
    return sorted(expanded(nodes[k], nodes) for k in re.findall(r'!(\d+)', match[1])) if match else []


def protection_calls(text):
    result = {}
    for body in re.findall(r'^define [^\n]*\{\n.*?^}', text, re.M | re.S):
        name = symbol_name(re.search(SYMBOL, body.splitlines()[0])[0])
        calls = Counter()
        for line in body.splitlines()[1:]:
            if re.search(r'\b(?:call|invoke|callbr)\b', line):
                calls.update(re.findall(PROTECTION_INTRINSICS, re.sub(STRING, '""', line)))
        if calls:
            result[name] = calls
    return result


def routing_registry(text, attached):
    """Require every discarded routing type to exist on its actual IR owner."""
    match = re.search(r'^!cfi.functions = (.+)$', text, re.M)
    if not match:
        return dict(named_registries=0, entries=0, unique_entries=0)
    nodes = metadata(text)
    entries = re.findall(r'!(\d+)', match[1])
    values = []
    for key in entries:
        value = nodes[key]
        entry = re.fullmatch(r'!\{!(' + STRING + r'), i8 ([012]), i64 -?\d+((?:, !\d+)*)\}', value)
        if entry is None:
            raise SystemExit('Unsupported split CFI routing entry: ' + value)
        owner = symbol_name(entry[1])
        type_nodes = re.findall(r'!(\d+)', entry[3])
        if not type_nodes or any((owner, expanded(nodes[k], nodes)) not in attached for k in type_nodes):
            raise SystemExit('Split CFI routing data is not represented by owner type attachments: ' + owner)
        values.append(expanded(value, nodes))
    return dict(named_registries=1, entries=len(entries), unique_entries=len(set(values)))


def summary_flags(dump, *, empty=False):
    blocks = re.findall(r'<FULL_LTO_GLOBALVAL_SUMMARY_BLOCK\b[^>]*>(.*?)</FULL_LTO_GLOBALVAL_SUMMARY_BLOCK>', dump, re.S)
    generic = re.findall(r'<GLOBALVAL_SUMMARY_BLOCK\b[^>]*>(.*?)</GLOBALVAL_SUMMARY_BLOCK>', dump, re.S)
    # LLVM emits the generic empty summary block for a member without any
    # global values. It still carries the required split-unit index flag.
    if not blocks and empty:
        blocks, generic = generic, []
    if len(blocks) != 1 or generic:
        raise SystemExit('Converted member lacks one regular full-LTO summary')
    values = re.findall(r'<FLAGS op0=(\d+)/>', blocks[0])
    if len(values) != 1 or not int(values[0]) & 8:
        raise SystemExit('Converted summary lacks the split-LTO-unit consistency flag')
    return int(values[0])


def convert_archive(archive, directory, env):
    """Keep the source archive intact; return a separately recorded full-LTO copy.

    Rust's split CFI units carry a ThinLTO routing registry in !cfi.functions.
    After recombining every unit, the attached !type metadata is authoritative.
    Remove that routing registry only when its types remain on their IR owners,
    retaining the actual type
    attachments, type-test/trap IR and protection flags. Recompute a *regular*
    full-LTO summary with split-unit consistency enabled for the final linker.
    """
    archive, directory = Path(archive).resolve(), Path(directory).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    report_path = directory / 'conversion.json'
    progress_path = directory / 'conversion-progress.json'
    report_path.unlink(missing_ok=True)
    configure_tools(env)
    report = dict(complete=False, input=str(archive), input_sha256=sha(archive), members=[], commands=[])

    def save(completed=False):
        destination = report_path if completed else progress_path
        temporary = destination.with_suffix('.json.tmp')
        temporary.write_text(json.dumps(report, indent=2) + '\n')
        temporary.replace(destination)

    def run(command, allow_end=False, stdout_path=None):
        command = command_tools(command, env)
        try:
            p = subprocess.run(command, env=env, capture_output=True, text=True, timeout=build_timeout(env))
        except subprocess.TimeoutExpired as error:
            report['commands'].append(dict(command=command, returncode=None, timed_out=True,
                timeout_seconds=build_timeout(env), expected_module_end=False,
                stdout=decoded_output(error.stdout), stderr=decoded_output(error.stderr)))
            save()
            raise SystemExit('Full-LTO command timed out: ' + ' '.join(command)) from error
        end = allow_end and p.returncode == 1 and 'module index out of range; bitcode file contains ' in p.stderr
        observation = dict(command=command, returncode=p.returncode,
            expected_module_end=end, stdout=p.stdout, stderr=p.stderr)
        if stdout_path is not None:
            stdout_path.write_text(p.stdout)
            observation.update(stdout='', stdout_file=str(stdout_path), stdout_sha256=sha(stdout_path))
        report['commands'].append(observation)
        save()
        if p.returncode and not end:
            raise SystemExit(p.stdout + p.stderr)
        return p

    names = run(['llvm-ar', 't', archive]).stdout.splitlines()
    if not names or len(set(names)) != len(names) or any(Path(n).name != n for n in names):
        raise SystemExit('Full LTO requires unique, basename-only Rust archive members')
    inputs = directory / 'inputs'
    outputs = directory / 'members'
    inputs.mkdir(exist_ok=True)
    outputs.mkdir(exist_ok=True)
    run(['llvm-ar', 'x', '--output', inputs, archive])
    members = []
    for index, name in enumerate(names):
        source = inputs / name
        if source.read_bytes()[:4] not in (b'BC\xc0\xde', b'\xde\xc0\x17\x0b'):
            raise SystemExit('Rust archive member is not deferred bitcode: ' + name)
        work = directory / ('unit-' + str(index))
        work.mkdir(exist_ok=True)
        parts = []
        original_definitions = set()
        original_flags = set()
        original_calls = {}
        for unit in range(MAX_UNITS + 1):
            part = work / ('part-' + str(unit) + '.bc')
            p = run(['llvm-modextract', '-n', str(unit), source, '-o', part], allow_end=True)
            if p.returncode:
                if f'bitcode file contains {unit} module(s)' not in p.stderr or not unit:
                    raise SystemExit('Unexpected Rust LTO unit count')
                break
            if unit == MAX_UNITS:
                raise SystemExit('Unsupported Rust LTO unit count above ' + str(MAX_UNITS))
            run(['llvm-dis', part, '-o', part.with_suffix('.ll')])
            text = part.with_suffix('.ll').read_text()
            original_definitions.update(types(text, True))
            original_flags.update(flags(text))
            for owner, calls in protection_calls(text).items():
                original_calls[owner] = original_calls.get(owner, Counter()) | calls
            parts.append(part)
        joined = work / 'joined.bc'
        run(['llvm-link', *parts, '-o', joined])
        run(['llvm-dis', joined, '-o', work / 'joined.ll'])
        before = (work / 'joined.ll').read_text()
        attached = types(before)
        if not original_definitions <= attached:
            raise SystemExit('Recombining split LTO units lost defined-object type metadata: ' + name)
        if not original_flags <= set(flags(before)):
            raise SystemExit('Recombining split LTO units changed input module flags: ' + name)
        if re.search(r'!"ThinLTO", i32 1', before):
            raise SystemExit('Unexpected ThinLTO mode in the pinned Rust split units: ' + name)
        joined_calls = protection_calls(before)
        if any(calls - joined_calls.get(owner, Counter()) for owner, calls in original_calls.items()):
            raise SystemExit('Recombining split LTO units lost protection intrinsic calls: ' + name)
        # No executable IR or !type attachment is changed by this text edit.
        lines = before.splitlines()
        routing = routing_registry(before, attached)
        clean = '\n'.join(line for line in lines if not line.startswith('!cfi.functions = ')) + '\n'
        # A profiled crate with no functions can retain only the profile-version
        # global and omit Rust's ThinLTO=0 flag. LLVM defaults its summary to
        # ThinLTO unless this explicit mode is present, even with --thinlto-bc=false.
        added_full_lto_mode = re.search(r'!"ThinLTO", i32 ', clean) is None
        if added_full_lto_mode:
            key = max(map(int, metadata(clean)), default=-1) + 1
            module_flags = re.search(r'^!llvm.module.flags = !\{(.*)\}$', clean, re.M)
            if module_flags:
                entries = ', '.join(filter(None, (module_flags[1], '!' + str(key))))
                clean = clean[:module_flags.start()] + '!llvm.module.flags = !{' + entries + '}' + clean[module_flags.end():]
            else:
                clean += '!llvm.module.flags = !{!' + str(key) + '}\n'
            clean += '!' + str(key) + ' = !{i32 1, !"ThinLTO", i32 0}\n'
        (work / 'regular.ll').write_text(clean)
        run(['llvm-as', work / 'regular.ll', '-o', work / 'regular.bc'])
        # Let LLVM's register allocator/backend choose ABI-safe clearing. Apply
        # the attribute to Rust, dependency and rebuilt-sysroot definitions, not
        # intrinsic declarations. Rebuild summaries only after adding it.
        owners = [symbol_name(re.search(SYMBOL, line)[0]) for line in clean.splitlines()
                  if line.startswith('define ')]
        if any(any(character in owner for character in ',\r\n') for owner in owners):
            raise SystemExit('Unsupported function name in register-clearing CSV')
        attributes = work / 'zero-registers.csv'
        attributes.write_text(''.join(owner + ',zero-call-used-regs=used\n' for owner in owners))
        run(['opt', '-passes=forceattrs', '--forceattrs-csv-path=' + str(attributes),
             work / 'regular.bc', '-o', work / 'zeroed.bc'])
        output = outputs / name
        run(['opt', '-passes=no-op-module', '--thinlto-bc=false', '--module-summary=true',
             '--thinlto-split-lto-unit=true', work / 'zeroed.bc', '-o', output])
        run(['llvm-dis', output, '-o', work / 'output.ll'])
        after = (work / 'output.ll').read_text()
        zeroing = register_zeroing(after)
        if zeroing['definitions'] != len(owners):
            raise SystemExit('Register-clearing rewrite changed the definition count')
        if types(after) != attached or flags(after) != flags(clean):
            raise SystemExit('Full-LTO rewrite changed type attachments or module protection flags: ' + name)
        if protection_calls(after) != joined_calls:
            raise SystemExit('Full-LTO rewrite changed protection intrinsic calls: ' + name)
        dump = run(['llvm-bcanalyzer', '-dump', output], stdout_path=work / 'summary.dump').stdout
        empty_summary = re.search(r'^(?:define |@)', after, re.M) is None
        summary = summary_flags(dump, empty=empty_summary)
        report['members'].append(dict(name=name, input_sha256=sha(source), output_sha256=sha(output),
            units=len(parts), type_attachments=len(attached),
            register_zeroing=zeroing,
            defined_type_attachments=len(original_definitions), type_attachments_preserved=True,
            protection_flags_preserved=True, protection_intrinsics_preserved=True,
            input_unit_flags_preserved=True, input_protection_calls_preserved=True,
            summary_flags=summary, empty_summary=empty_summary,
            added_full_lto_mode=added_full_lto_mode, split_lto_unit_summary=True,
            removed_split_routing_registries=routing['named_registries'], routing=routing))
        save()
        members.append(output)
    result = directory / 'full.a'
    result.unlink(missing_ok=True)
    run(['llvm-ar', 'rcsD', result, *members])
    if run(['llvm-ar', 't', result]).stdout.splitlines() != names:
        raise SystemExit('Full-LTO archive member order changed')
    report.update(complete=True, output=str(result), output_sha256=sha(result))
    save(completed=True)
    if json.loads(report_path.read_text()) != report:
        raise SystemExit('Full-LTO completion report readback mismatch')
    return result


def prepare_link(binary):
    """Invalidate stale link evidence before invoking the final linker."""
    binary = Path(binary).resolve()
    binary.unlink(missing_ok=True)
    for suffix in ('.0.4.opt.bc', '.lto.ll', '.lto.json'):
        Path(str(binary) + suffix).unlink(missing_ok=True)
    # Observe the filesystem's own timestamp clock and granularity. A wall-clock
    # sample can be newer than a file created immediately afterward.
    anchor = Path(str(binary) + '.link-start')
    anchor.write_bytes(b'full-LTO link start\n')
    return dict(binary=str(binary), started_ns=anchor.stat().st_mtime_ns,
                clock='filesystem', anchor=str(anchor))


def check_link_freshness(binary, link):
    binary = Path(binary).resolve()
    module = Path(str(binary) + '.0.4.opt.bc')
    if link['binary'] != str(binary):
        raise SystemExit('Full-LTO link observation belongs to a different output')
    if not module.is_file() or not binary.is_file():
        raise SystemExit('Final linker did not produce its binary and optimized LTO module')
    freshness = dict(started_ns=link['started_ns'], clock=link['clock'],
                     binary_mtime_ns=binary.stat().st_mtime_ns,
                     module_mtime_ns=module.stat().st_mtime_ns)
    if min(freshness['binary_mtime_ns'], freshness['module_mtime_ns']) < link['started_ns']:
        raise SystemExit('Final binary or optimized module predates the current link')
    return freshness


def inspect_link(binary, env, required=('malloc', 'irralloc_malloc'), *, link,
                 require_register_zeroing=False):
    """Reject a final link without a single regular LTO module and its bodies."""
    binary = Path(binary).resolve()
    freshness = check_link_freshness(binary, link)
    module = Path(str(binary) + '.0.4.opt.bc')
    text_file = Path(str(binary) + '.lto.ll')
    command = command_tools(['llvm-dis', module, '-o', text_file], env)
    try:
        p = subprocess.run(command, env=env, capture_output=True, text=True, timeout=build_timeout(env))
    except subprocess.TimeoutExpired as error:
        raise SystemExit('Full-LTO inspection timed out: ' + ' '.join(command)
                         + '\n' + decoded_output(error.stderr)) from error
    if p.returncode:
        raise SystemExit(p.stderr)
    text = text_file.read_text()
    if re.search(r'!"ThinLTO", i32 1', text) or not re.search(r'!"ThinLTO", i32 0', text):
        raise SystemExit('Final link did not produce a regular full-LTO module')
    definitions = {symbol_name(re.search(SYMBOL, line)[0]) for line in text.splitlines()
                   if line.startswith('define ')}
    if not all(any(name == s or name.startswith(s + '.') for name in definitions) for s in required):
        raise SystemExit('Expected Rust/native definitions missing from final full-LTO module')
    record = dict(complete=True, mode='deferred-full', module=str(module), sha256=sha(module),
                  binary_sha256=sha(binary), required_definitions=list(required), link_freshness=freshness,
                  regular_full_lto=True, command=command,
                  limits='Full-LTO IR and executed probes establish the selected pipeline; no hardware enforcement or workload-independent performance claim follows.')
    if require_register_zeroing:
        record['register_zeroing'] = register_zeroing(text, allow_cfi_jump_tables=True)
    Path(str(binary) + '.lto.json').write_text(json.dumps(record, indent=2) + '\n')
    return record
