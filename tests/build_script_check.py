#!/usr/bin/env python3
"""Regress build/evidence failure paths without rebuilding allocator fixtures."""
import argparse
import ast
import hashlib
import json
import os
import signal
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import hardening
import toolchain
from process_policy import build_timeout, decoded_output
from rust_lint_policy import RUST_LINT_FLAGS, with_owned_rust_lints
from validation import allocator_source_hashes, matching_build_source, require
import record_miri
from elf_layout import allocated_sections, read_layout
from profile_counts import counter_site


def extracted_function(filename, name, namespace):
    tree = ast.parse((ROOT / filename).read_text())
    node = next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == name)
    exec(compile(ast.Module(body=[node], type_ignores=[]), filename, 'exec'), namespace)
    return namespace[name]


class BuildScripts(unittest.TestCase):
    def test_enforced_protection_rejection_precedes_positive_padding(self):
        body = ast.parse((ROOT / 'verify.py').read_text()).body
        first = next(index for index, node in enumerate(body)
                     if isinstance(node, ast.Assign) and any(
                         isinstance(target, ast.Name) and target.id == 'contracts'
                         for target in node.targets))
        last = next(index for index, node in enumerate(body)
                    if isinstance(node, ast.Assign) and any(
                        isinstance(target, ast.Name) and target.id == 'label_warning'
                        for target in node.targets))
        compiled, commands = [], []

        def compile_fixture(_compiler, name):
            compiled.append(name)
            return name

        namespace = dict(cc='clang', compile_fixture=compile_fixture,
                         run=lambda command, **_kwargs: commands.append(command),
                         boolean=lambda _name, _default: True,
                         capabilities={'pkey_available': False},
                         signal=signal, sys=sys, TARGET='x86_64-unknown-linux-gnu',
                         OUT=self.directory)
        code = compile(ast.Module(body=body[first:last], type_ignores=[]), 'verify.py', 'exec')
        with patch('builtins.print'), self.assertRaises(SystemExit) as stopped:
            exec(code, namespace)
        self.assertEqual(stopped.exception.code, 0)
        self.assertEqual(compiled, ['contracts'])
        self.assertEqual(commands[0], ['contracts'])
        self.assertEqual(commands[1][:2], ['cargo', 'rustc'])
        compiled.clear()
        commands.clear()
        namespace['capabilities'] = {'pkey_available': True}
        exec(code, namespace)
        self.assertEqual(compiled, ['contracts', 'padding'])
        self.assertEqual(commands, [['padding'], ['padding', 'compiler']])

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)
        toolchain._TOOL_CACHE.clear()
        self.addCleanup(toolchain._TOOL_CACHE.clear)

    def invoke(self, script, *arguments, optimized=False, env=None):
        return subprocess.run([sys.executable, *(['-O'] if optimized else []),
                               str(ROOT / script), *map(str, arguments)],
                              cwd=ROOT, env=env, text=True, capture_output=True, timeout=30)

    def test_rustc_wrapper_restricts_both_crate_name_spellings(self):
        source = self.directory / 'restricted.rs'
        source.write_text('#![no_std]\npub unsafe fn restricted() {}\n')
        for name in (['--crate-name', 'chacha20'], ['--crate-name=chacha20']):
            result = self.invoke('rustc_policy.py', shutil.which('rustc'), *name,
                                 '--crate-type=lib', '--edition=2024', '--cap-lints=allow',
                                 source, '-o', self.directory / 'restricted.rlib')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('unsafe', result.stderr)
            self.assertIn('-F unsafe-code', result.stderr)

    def test_source_filename_cannot_disable_overflow_checks(self):
        source = self.directory / 'sanitizer=cfi.rs'
        source.write_text('#![no_std]\n#[unsafe(no_mangle)]\npub extern \"C\" fn add_one(value: u64) -> u64 { value + 1 }\n')
        output = self.directory / 'checked.ll'
        result = self.invoke('rustc_policy.py', shutil.which('rustc'),
                             '--crate-name', 'policy_probe', '--crate-type=lib',
                             '--edition=2024', '--emit=llvm-ir', '-Coverflow-checks=no',
                             source, '-o', output)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('panic_const_add_overflow', output.read_text())

    def test_rustc_wrapper_rejects_opaque_response_files_before_execution(self):
        result = self.invoke('rustc_policy.py', self.directory / 'unavailable-compiler',
                             '@' + str(self.directory / 'unavailable-arguments'))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('response files are unsupported', result.stderr)
        self.assertNotIn('Traceback', result.stderr)

    def test_rustc_lint_policy_only_targets_owned_sources(self):
        for source in ('src/lib.rs', 'tests/miri/main.rs', 'tests/lock_errno.rs'):
            with self.subTest(source=source):
                command = ['rustc', ROOT / source]
                selected = with_owned_rust_lints(command)
                self.assertEqual(selected, [*command, *RUST_LINT_FLAGS])
                self.assertEqual(with_owned_rust_lints(selected), selected)
        for source in ('build.rs', 'vendor/cfg-if/src/lib.rs', 'rust/irralloc-allocator/src/lib.rs'):
            with self.subTest(source=source):
                command = ['rustc', ROOT / source]
                self.assertEqual(with_owned_rust_lints(command), command)
        self.assertEqual(with_owned_rust_lints(['rustc', '-vV']), ['rustc', '-vV'])

    def test_missing_build_has_no_fixture_side_effects(self):
        for optimized in (False, True):
            missing = self.directory / ('missing-' + str(optimized))
            for script in ('verify.py', 'tests/review_check.py', 'tests/metadata_pool_check.py'):
                result = self.invoke(script, '--build-dir', missing, optimized=optimized)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('Complete build.py', result.stderr)
                self.assertNotIn('Traceback', result.stderr)
                self.assertFalse(missing.exists())

    def completed_build(self):
        build = self.directory / 'build'
        build.mkdir()
        configuration = b'{}'
        library = b'controlled validation fixture'
        (build / 'configuration.json').write_bytes(configuration)
        (build / 'libirralloc.so').write_bytes(library)
        (build / 'build-complete.json').write_text(json.dumps(dict(
            complete=True, lto='deferred-full',
            binary_sha256=hashlib.sha256(library).hexdigest(),
            configuration_sha256=hashlib.sha256(configuration).hexdigest())))
        return build

    def test_completed_build_rejects_replaced_outputs(self):
        build = self.completed_build()
        for filename, diagnostic in [
            ('libirralloc.so', 'library digest'),
            ('configuration.json', 'configuration digest'),
        ]:
            path = build / filename
            original = path.read_bytes()
            path.write_bytes(original + b' ')
            for optimized in (False, True):
                result = self.invoke('verify.py', '--build-dir', build, optimized=optimized)
                self.assertIn(diagnostic, result.stderr)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((build / 'fixtures').exists())
            path.write_bytes(original)

    def test_package_install_rejects_mismatched_header_before_staging(self):
        build = self.completed_build()
        configuration = b'{"CONFIG_NATIVE":"false"}'
        (build / 'configuration.json').write_bytes(configuration)
        (build / 'toolchain.json').write_text('{"cxx_standard_library":"libstdc++"}')
        marker = build / 'build-complete.json'
        values = json.loads(marker.read_text())
        values.update(configuration_sha256=hashlib.sha256(configuration).hexdigest(),
                      header_sha256=hashlib.sha256(b'unrelated header').hexdigest())
        marker.write_text(json.dumps(values))
        stage = self.directory / 'stage'
        result = self.invoke('packaging/install.py', '--build-dir', build, '--pkgdir', stage,
                             '--system-licenses', 'debian', optimized=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Public header differs', result.stderr)
        self.assertFalse(stage.exists())

    def test_build_source_requires_the_recorded_vendor_tree(self):
        source_root = self.directory / 'source'
        dependency = source_root / 'vendor/example/src/lib.rs'
        dependency.parent.mkdir(parents=True)
        original = b'pub const VERSION: u32 = 1;\n'
        dependency.write_bytes(original)
        build = self.completed_build()
        source = {'sha256': allocator_source_hashes(source_root)}
        self.assertIn('vendor/example/src/lib.rs', source['sha256'])
        recorded = json.dumps(source).encode()
        record = build / 'build-source.json'
        record.write_bytes(recorded)
        marker = {'source_sha256': hashlib.sha256(recorded).hexdigest()}
        self.assertEqual(matching_build_source(build, source_root, marker), source)
        dependency.write_bytes(original.replace(b'1', b'2'))
        with self.assertRaisesRegex(SystemExit, 'build inputs differ'):
            matching_build_source(build, source_root, marker)
        dependency.write_bytes(original)
        record.write_bytes(recorded + b' ')
        with self.assertRaisesRegex(SystemExit, 'source record digest'):
            matching_build_source(build, source_root, marker)

    def test_standalone_drivers_reject_missing_build_with_optimization(self):
        missing = self.directory / 'absent-build'
        for script in ('tests/compatibility_check.py', 'tests/refcount_check.py',
                       'tests/gvisor_check.py', 'tests/wrapper_check.py'):
            for optimized in (False, True):
                result = self.invoke(script, '--build-dir', missing, optimized=optimized)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('Complete build.py', result.stderr)
                self.assertNotIn('Traceback', result.stderr)
        self.assertFalse(missing.exists())

    def test_metadata_options_have_actionable_diagnostics(self):
        build = self.completed_build()
        result = self.invoke('tests/metadata_pool_check.py', '--build-dir', build)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('requires CONFIG_TYPE_METADATA_REGION_SIZE=4096', result.stderr)
        self.assertNotIn('KeyError', result.stderr)

    def test_review_fixtures_respect_disabled_or_bounded_isolation(self):
        body = ast.parse((ROOT / 'tests/review_check.py').read_text()).body
        first = next(index for index, node in enumerate(body)
                     if isinstance(node, ast.Assign) and any(
                         isinstance(target, ast.Name) and target.id == 'canary'
                         for target in node.targets))
        last = next(index for index, node in enumerate(body)
                    if isinstance(node, ast.Assign) and any(
                        isinstance(target, ast.Name) and target.id == 'maximum'
                        for target in node.targets))
        policy = body[first:last]
        fixture_blocks = [node for node in body if isinstance(node, ast.If) and
                          any(isinstance(child, ast.Constant) and child.value in
                              ('canary_states', 'adjacent_canaries') for child in ast.walk(node))]
        code = compile(ast.Module(body=[*policy, *fixture_blocks], type_ignores=[]),
                       'review-fixture-selection', 'exec')
        for options, private in [({}, True), ({'CONFIG_ISOLATED_TYPES_MAX': '0'}, False),
                                 ({'CONFIG_ISOLATED_VA_BUDGET': '0'}, False),
                                 ({'CONFIG_ISOLATED_VA_BUDGET': '12288'}, False)]:
            calls = []
            configuration = {'CONFIG_GUARDED_SAMPLE_RATE': '0', **options}
            exec(code, dict(configuration=configuration, signal=signal,
                            compile_fixture=lambda name: name,
                            run=lambda command, *_args, **_kwargs: calls.append(command)))
            self.assertIn(['adjacent_canaries', 'valid'], calls)
            self.assertIn(['adjacent_canaries', 'cleared'], calls)
            self.assertIn(['adjacent_canaries', 'privileged'], calls)
            self.assertEqual(['canary_states'] in calls, private)
            self.assertEqual(['adjacent_canaries', 'private-valid'] in calls, private)
            self.assertEqual(['adjacent_canaries', 'trusted-private-valid'] in calls, private)

    def test_profile_failure_does_not_reserve_output(self):
        output = self.directory / 'profiles'
        build = self.directory / 'build'
        for _ in range(2):
            result = self.invoke('tests/profile_counts.py', '--build-dir', build, '--output', output)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())
        build = self.completed_build()
        (build / 'profiling.json').write_text('{"kind":null}')
        result = self.invoke('tests/profile_counts.py', '--build-dir', build, '--output', output)
        self.assertIn('IRRALLOC_PROFILE_DIR', result.stderr)
        self.assertFalse(output.exists())

    def test_evidence_import_needs_no_compilers(self):
        selected = {**os.environ, 'PATH': '/nonexistent',
                    'PYTHONPATH': str(ROOT / 'tests') + os.pathsep + str(ROOT)}
        for optimized in (False, True):
            result = subprocess.run([sys.executable, *(['-O'] if optimized else []), '-c',
                'import evidence_check; print("imported without LLVM")'], env=selected,
                text=True, capture_output=True, timeout=30)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('imported without LLVM', result.stdout)

    def test_evidence_requires_complete_matrix_profile_counts(self):
        matrix = self.directory / 'matrix-results.json'
        profile = self.directory / 'production'
        profile.mkdir()
        (profile / 'configuration.json').write_text('{}')
        (profile / 'review-results.json').write_text(json.dumps({'checks': [
            {'passed': True, 'label': 'owned Rust strict Clippy audit'},
        ]}))
        output = self.directory / 'evidence.json'
        completed = {'profiles': [{'name': 'production'}], 'commands': [{'returncode': 0}]}
        invalid = [
            (dict(completed, profiles=[]), 'No completed matrix profiles'),
            (dict(completed, profiles=completed['profiles'] * 2), 'Duplicate matrix profiles'),
            (dict(completed, commands=[]), 'Missing or failed matrix commands'),
            (dict(completed, complete=False, requested_profiles=['production']), 'Incomplete matrix'),
            (dict(completed, complete=True, requested_profiles=['production', 'default-ub']),
             'Incomplete matrix'),
        ]
        for data, diagnostic in invalid:
            with self.subTest(diagnostic=diagnostic, data=data):
                matrix.write_text(json.dumps(data))
                result = self.invoke('tests/evidence_check.py', '--native', self.directory,
                                     '--output', output, optimized=True)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(diagnostic, result.stderr)
                self.assertFalse(output.exists())
        for data in [completed, dict(completed, complete=True, requested_profiles=['production'])]:
            matrix.write_text(json.dumps(data))
            result = self.invoke('tests/evidence_check.py', '--native', self.directory, '--output', output)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(output.read_text())['profiles'], 1)

    def fake_versions(self, command, _env):
        name = Path(command[0]).name
        if '--print' in command:
            return '{"llvm-target":"x86_64-unknown-linux-gnu","target-pointer-width":"64"}'
        if '-dumpmachine' in command:
            return 'x86_64-unknown-linux-gnu'
        if '--help-hidden' in ' '.join(command):
            return '  --polly  enable Polly'
        if name in ('clang', 'clang++'):
            return 'clang version 23.1.8'
        if name == 'rustc':
            return 'rustc 1.100.1'
        if name == 'cargo':
            return 'cargo 1.100.1'
        if name in ('rustfmt', 'cargo-clippy', 'clippy-driver'):
            return name + ' packaged build'
        return 'LLVM version 23.1.8'

    def test_exporter_separates_cet_notes_from_entry_instrumentation(self):
        import record_verification
        entry = '00000100 <malloc>:\n 100: f3 0f 1e fa   endbr64\n'
        observed = record_verification.cet_observations('x86 feature: SHSTK', entry)
        self.assertEqual(observed, dict(ibt_note=False, shstk_note=True, malloc_endbr64=True))
        self.assertFalse(record_verification.cet_observations('', entry)['shstk_note'])
        self.assertFalse(record_verification.cet_observations('SHSTK', '100 <malloc>:\n 100: ret\n')['malloc_endbr64'])
        self.assertTrue(record_verification.cet_observations('IBT, SHSTK', entry)['ibt_note'])

    def test_commit_free_rust_uses_source_package_matching(self):
        selected = {'PATH': '/controlled-tools', 'IRRALLOC_TOOLS_READY': '7'}
        with (patch.object(toolchain.shutil, 'which', side_effect=lambda name, **_kw: '/controlled-tools/' + name),
              patch.object(toolchain, 'output', side_effect=self.fake_versions),
              patch.object(toolchain, 'package_source', return_value='rpm:rust-1.100.1.src.rpm')):
            toolchain.configure_tools(selected)
        provenance = json.loads(selected['IRRALLOC_RUST_TOOL_PROVENANCE'])
        self.assertTrue(all(item['method'] == 'distro-source-package' for item in provenance.values()))
        with patch.object(toolchain, 'output', side_effect=AssertionError('selection should be cached locally')):
            toolchain.configure_tools(selected.copy())

    def test_inherited_ready_marker_cannot_skip_version_checks(self):
        with (patch.object(toolchain.shutil, 'which', side_effect=lambda name, **_kw: '/controlled-tools/' + name),
              patch.object(toolchain, 'output', return_value='clang version 99.0.0')):
            with self.assertRaisesRegex(SystemExit, 'requires Clang 23.1.8'):
                toolchain.configure_tools({'PATH': '/controlled-tools', 'IRRALLOC_TOOLS_READY': '7'})

    def test_commit_free_rust_rejects_unmatched_packages(self):
        with (patch.object(toolchain.shutil, 'which', side_effect=lambda name, **_kw: '/controlled-tools/' + name),
              patch.object(toolchain, 'output', side_effect=self.fake_versions),
              patch.object(toolchain, 'package_source', return_value=None)):
            with self.assertRaisesRegex(SystemExit, 'must match the selected Rust compiler'):
                toolchain.configure_tools({'PATH': '/controlled-tools'})

    def test_rust_configuration_never_chmods_source(self):
        with (patch.object(hardening, 'configure_tools'),
              patch.object(Path, 'chmod', side_effect=AssertionError('read-only source'))):
            hardening.configure_rust({}, False)

    def test_rust_configuration_is_idempotent_and_reapplies_changed_policy(self):
        for native in (False, True):
            selected = {'RUSTFLAGS': '--cfg custom_input', 'IRRALLOC_LAYOUT_SEED': '123'}
            with patch.object(hardening, 'configure_tools'):
                first = hardening.configure_rust(selected, native)
                original = selected.copy()
                self.assertEqual(hardening.configure_rust(selected, native), first)
                self.assertEqual(selected, original)
                selected['CONFIG_RUST_UB_CHECKS'] = 'true'
                changed = hardening.configure_rust(selected, native)
                self.assertEqual(changed[-4:], ['-Z', 'randomize-layout=yes', '-Z', 'layout-seed=123'])
                self.assertEqual(changed[changed.index('ub-checks=yes') - 1], '-Z')
                self.assertEqual(hardening.configure_rust(selected, native), changed)

    def test_layout_seed_rejects_non_ascii_and_out_of_range_input(self):
        with patch.object(hardening, 'configure_tools'):
            for seed in ('١٢٣', '１２３', '-1', '', '18446744073709551616'):
                with self.subTest(seed=seed), self.assertRaisesRegex(SystemExit, 'unsigned 64-bit'):
                    hardening.configure_rust({'IRRALLOC_LAYOUT_SEED': seed}, False)
            hardening.configure_rust({'IRRALLOC_LAYOUT_SEED': '18446744073709551615'}, False)

    def test_llvm_version_requires_a_complete_version_token(self):
        for version in ('123.1.80', '23.1.80', '123.1.8', '23.1.8.1'):
            def output(command, env):
                if Path(command[0]).name == 'ld.lld':
                    return 'LLD ' + version
                return self.fake_versions(command, env)
            with (patch.object(toolchain.shutil, 'which',
                               side_effect=lambda name, **_kw: '/controlled-tools/' + name),
                  patch.object(toolchain, 'output', side_effect=output)):
                with self.subTest(version=version), self.assertRaisesRegex(SystemExit, 'requires LLVM 23.1.8'):
                    toolchain.configure_tools({'PATH': '/controlled-tools'})

    def test_build_deadline_and_timeout_record(self):
        self.assertEqual(build_timeout({}), 1800)
        self.assertEqual(build_timeout({'IRRALLOC_BUILD_TIMEOUT': '3600'}), 3600)
        for invalid in ('0', '-1', 'nan', 'inf', 'invalid'):
            with self.assertRaises(SystemExit):
                build_timeout({'IRRALLOC_BUILD_TIMEOUT': invalid})
        records = []
        namespace = dict(subprocess=subprocess, ROOT=ROOT, OUT=self.directory, records=records,
                         env={'IRRALLOC_BUILD_TIMEOUT': '0.2'}, time=__import__('time'),
                         command_tools=lambda command, _env: list(map(str, command)),
                         build_timeout=build_timeout, decoded_output=decoded_output,
                         json=json, shlex=__import__('shlex'), sys=sys)
        run = extracted_function('build.py', 'run', namespace)
        with self.assertRaisesRegex(SystemExit, 'Build command timed out.*python'):
            run([sys.executable, '-c', 'import time; print("partial",flush=True); time.sleep(5)'])
        observed = json.loads((self.directory / 'build-results.json').read_text())[-1]
        self.assertTrue(observed['timed_out'])
        self.assertIsNone(observed['returncode'])
        self.assertEqual(observed['stdout'], 'partial\n')
        self.assertEqual(observed['timeout_seconds'], 0.2)

    def test_verification_timeout_records_decode_bytes(self):
        for filename in ('verify.py', 'tests/review_check.py'):
            checks = []
            destination = self.directory / Path(filename).name
            namespace = dict(subprocess=subprocess, ROOT=ROOT, records=checks, checks=checks,
                             env={}, REPORT=destination, PROGRESS=destination, pathlib=__import__('pathlib'),
                             configuration={}, capabilities={}, build_marker={'binary_sha256': 'test'},
                             time=__import__('time'), json=json, decoded_output=decoded_output,
                             command_tools=lambda command, _env: command,
                             save=lambda _path, _complete: None)
            if filename == 'verify.py':
                namespace['save_report'] = extracted_function(filename, 'save_report', namespace)
            run = extracted_function(filename, 'run', namespace)
            with patch.object(subprocess, 'run', side_effect=subprocess.TimeoutExpired(
                    ['controlled'], 1, output=b'partial\n', stderr=b'bad byte: \xff\n')):
                with self.assertRaises(SystemExit):
                    if filename == 'verify.py':
                        run(['controlled'])
                    else:
                        run(['controlled'], 'controlled timeout')
            self.assertEqual(checks[-1]['stdout'], 'partial\n')
            self.assertEqual(checks[-1]['stderr'], 'bad byte: \ufffd\n')
            self.assertFalse(checks[-1]['passed'])

    def test_export_checks_require_exact_symbol_names(self):
        tree = ast.parse((ROOT / 'verify.py').read_text())
        checks = [node for node in tree.body if isinstance(node, ast.Expr)
                  and isinstance(node.value, ast.Call) and isinstance(node.value.func, ast.Name)
                  and node.value.func.id == 'require' and 'export_names' in ast.unparse(node)]
        # Existing exported names provide the positive control; each mutation
        # removes only the short ABI name and leaves its longer sibling present.
        names = {'__typed_alloc_v1_aligned_alloc', '__typed_alloc_v1_posix_memalign',
                 '__typed_alloc_v1_free_sized', '__typed_alloc_v1_free_aligned_sized',
                 '__typed_alloc_v1_calloc', '__typed_alloc_v1_malloc', 'irralloc_malloc',
                 'irralloc_malloc_usable_size', '__typed_alloc_v1_realloc',
                 '__typed_alloc_v1_reallocarray', '__typed_alloc_v1_set_type_checking',
                 '__typed_alloc_v1_type_checking', '__typed_alloc_v1_allow_alias',
                 'irralloc_set_compiler_managed', 'irralloc_set_zero_on_retire',
                 'irralloc_suppress_interior_reference_warning', 'irralloc_refcount_unsafe_allow',
                 'irralloc_refcount_unsafe_revoke', 'irralloc_enable_privileged',
                 'irralloc_get_privileged_status', 'irralloc_last_allocation_failure'}
        # Select the required allocation-entry check, independently of the
        # C++ delete-name construction and other ABI policy checks.
        selected = next(node for node in checks if 'irralloc_malloc' in ast.unparse(node))
        code = compile(ast.Module(body=[selected], type_ignores=[]), 'export-policy', 'exec')
        exec(code, dict(export_names=names, require=require))
        for missing in ('irralloc_malloc', '__typed_alloc_v1_realloc', '__typed_alloc_v1_malloc'):
            with self.assertRaises(SystemExit):
                exec(code, dict(export_names=names - {missing}, require=require))

    def test_elf_geometry_rejects_misalignment_under_optimized_python(self):
        code = '''import struct
from pathlib import Path
from unittest.mock import patch
from elf_layout import read_layout
raw = bytearray(256)
raw[:6] = b'\\x7fELF\\x02\\x01'
struct.pack_into('<H', raw, 18, 62)
struct.pack_into('<Q', raw, 32, 64)
struct.pack_into('<HH', raw, 54, 56, 1)
struct.pack_into('<IIQQQQQQ', raw, 64, 1, 0, 128, 4096, 0, 56, 56, 4096)
struct.pack_into('<7Q', raw, 128, 2, 0, 8, 16, 64, 8, 32)
with patch.object(Path, 'read_bytes', return_value=bytes(raw)), patch('elf_layout.subprocess.check_output',
    return_value='1000 R irralloc_internal_layout\\n2001 D irralloc_type_policy_page\\n'):
    read_layout(Path('controlled-elf'), {'NM':'controlled-nm'})
'''
        for optimized in (False, True):
            result = subprocess.run([sys.executable, *(['-O'] if optimized else []), '-c', code],
                                    cwd=ROOT, text=True, capture_output=True, timeout=30)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('page % 4096', result.stderr)
            self.assertNotIn('Traceback', result.stderr)

    def test_elf_geometry_checks_descriptor_overlap_and_region_alignment(self):
        raw = bytearray(256)
        raw[:6] = b'\x7fELF\x02\x01'
        struct.pack_into('<H', raw, 18, 62)
        struct.pack_into('<Q', raw, 32, 64)
        struct.pack_into('<HH', raw, 54, 56, 1)
        struct.pack_into('<IIQQQQQQ', raw, 64, 1, 0, 128, 4096, 0, 56, 56, 4096)
        symbols = '1000 R irralloc_internal_layout\n2000 D irralloc_type_policy_page\n'
        for values, valid in (
                ((2, 0, 8, 0, 64, 8, 16), True),
                ((2, 0, 8, 16, 64, 8, 4), False),
                ((2, 0, 8, 16, 72, 3, 32), False)):
            struct.pack_into('<7Q', raw, 128, *values)
            with patch.object(Path, 'read_bytes', return_value=bytes(raw)), patch(
                    'elf_layout.subprocess.check_output', return_value=symbols):
                if valid:
                    self.assertEqual(read_layout(Path('controlled-elf'), {'NM': 'nm'})['choice'], 0)
                else:
                    with self.assertRaises(SystemExit):
                        read_layout(Path('controlled-elf'), {'NM': 'nm'})

    def test_allocated_sections_validate_extents_and_preserve_multiplicity(self):
        source = self.directory / 'section-data'
        source.write_bytes(b'ab')
        def listing(offset, size, kind=1, copies=1):
            section = dict(Name={'Name': '.data'}, Type={'Value': kind},
                           Flags={'Value': 3}, Address=4096, Offset=offset, Size=size,
                           AddressAlignment=1, EntrySize=0)
            return json.dumps([{'Sections': [{'Section': section}] * copies}])
        self.assertEqual(len(allocated_sections(source, listing(0, 1, copies=2))), 2)
        self.assertEqual(allocated_sections(source, listing(0, 1))[0][-1], b'a')
        self.assertEqual(allocated_sections(source, listing(99, 100, kind=8))[0][-1], b'')
        for offset, size in ((3, 0), (1, 2), (-1, 1)):
            with self.assertRaises(SystemExit):
                allocated_sections(source, listing(offset, size))

    def test_profile_counter_offsets_require_alignment_and_bounds(self):
        symbols = {'__profc_fixture': [11, 22]}
        self.assertEqual(counter_site(
            '%v = atomicrmw add ptr @__profc_fixture, i64 1 monotonic, align 8',
            symbols), (0, 11))
        for offset, valid in ((8, True), (9, False), (16, False), (-8, False)):
            line = ('%v = atomicrmw add ptr getelementptr inbounds nuw '
                    f'(i8, ptr @__profc_fixture, i64 {offset}), i64 1 monotonic, align 8')
            if valid:
                self.assertEqual(counter_site(line, symbols), (1, 22))
            else:
                with self.assertRaises(SystemExit):
                    counter_site(line, symbols)

    def test_older_link_evidence_requires_rebuild(self):
        binary = self.directory / 'library.so'
        module = self.directory / 'module.bc'
        binary.write_bytes(b'controlled binary')
        module.write_bytes(b'controlled module')
        record = dict(complete=True, regular_full_lto=True, mode='deferred-full',
                      binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                      module=str(module), sha256=hashlib.sha256(module.read_bytes()).hexdigest())
        (self.directory / 'full-lto.json').write_text(json.dumps(record))
        (self.directory / 'full-lto').mkdir()
        (self.directory / 'full-lto/conversion.json').write_text('{}')
        body = ast.parse((ROOT / 'verify.py').read_text()).body
        start = next(index for index, node in enumerate(body) if isinstance(node, ast.Assign)
                     and any(isinstance(target, ast.Name) and target.id == 'lto_record' for target in node.targets))
        end = next(index for index, node in enumerate(body) if isinstance(node, ast.FunctionDef)
                   and node.name == 'compile_fixture')
        code = compile(ast.Module(body=body[start:end], type_ignores=[]), 'link-evidence', 'exec')
        with self.assertRaisesRegex(SystemExit, 'Rebuild.*link_freshness evidence is missing'):
            exec(code, dict(OUT=self.directory, private=binary, json=json,
                            pathlib=__import__('pathlib'), require=require, records=[]))

    def test_release_primary_and_signing_subkey(self):
        primary = record_miri.RELEASE_KEY
        subkey = 'A' * 40
        def status(signing, owner=None):
            return '[GNUPG:] VALIDSIG ' + signing + ' 2026-11-07 1794009600 0 4 0 1 10 00' + (
                ' ' + owner if owner else '') + '\n'
        self.assertTrue(record_miri.release_signature_matches(status(primary)))
        self.assertTrue(record_miri.release_signature_matches(status(subkey, primary)))
        self.assertFalse(record_miri.release_signature_matches(status(subkey, 'B' * 40)))
        self.assertFalse(record_miri.release_signature_matches(status(primary, 'B' * 40)))
        self.assertFalse(record_miri.release_signature_matches('[GNUPG:] GOODSIG ' + primary))
        self.assertFalse(record_miri.release_signature_matches('[GNUPG:] VALIDSIG ' + primary))
        for rejected in ('EXPKEYSIG', 'REVKEYSIG', 'EXPSIG', 'BADSIG', 'ERRSIG',
                         'SIGEXPIRED', 'KEYREVOKED', 'FAILURE', 'NODATA', 'NO_PUBKEY'):
            with self.subTest(status=rejected):
                self.assertFalse(record_miri.release_signature_matches(
                    status(primary) + '[GNUPG:] ' + rejected + ' rejected\n'))

    def test_package_evidence_uses_producer_paths(self):
        build = self.directory / 'package'
        build.mkdir()
        observed = []
        def fake_run(command, **kwargs):
            if command[0] == 'git':
                return subprocess.CompletedProcess(command, 1, '', 'no history fixture')
            driver = Path(command[1]).name
            if driver == 'rust_cfi_check.py':
                directory = Path(command[command.index('--build-dir') + 1]) / 'rust-cfi-dispatch'
                directory.mkdir(parents=True, exist_ok=True)
                (directory / 'rust-cfi-results.json').write_text('{}')
            if driver == 'matrix.py':
                base = Path(command[command.index('--output') + 1])
                for profile in ('production', 'default-ub'):
                    directory = base / ('rust-cfi-' + profile)
                    directory.mkdir(parents=True, exist_ok=True)
                    (directory / 'rust-cfi-results.json').write_text('{}')
            if driver == 'evidence_check.py':
                paths = [Path(command[index + 1]) for index, part in enumerate(command) if part == '--rust-cfi']
                self.assertEqual(len(paths), 6)
                self.assertTrue(all(path.is_file() for path in paths), paths)
                observed.extend(paths)
            return subprocess.CompletedProcess(command, 0, '', '')
        with (patch.object(sys, 'argv', ['check.py', '--build-dir', str(build)]),
              patch.object(subprocess, 'run', side_effect=fake_run)):
            runpy.run_path(str(ROOT / 'packaging/check.py'), run_name='__main__')
        self.assertEqual(len(observed), 6)
        self.assertTrue(json.loads((build / 'package-checks/completion.json').read_text())['complete'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    output = Path(args.output).resolve()
    output.mkdir(parents=True, exist_ok=True)
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(BuildScripts)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    sources = ['build.py', 'toolchain.py', 'hardening.py', 'process_policy.py', 'validation.py',
               'rustc_policy.py', 'rust_lint_policy.py', 'signature_policy.py', '.github/ci/toolchain.py',
               'packaging/check.py', 'verify.py', 'tests/review_check.py', 'tests/record_miri.py',
               'tests/profile_counts.py', 'tests/record_verification.py', 'tests/metadata_pool_check.py',
               'tests/build_script_check.py']
    (output / 'script-results.json').write_text(json.dumps(dict(complete=result.wasSuccessful(),
        tests=result.testsRun, failures=len(result.failures), errors=len(result.errors),
        optimized_python=not __debug__, sources={name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest()
                                                for name in sources}), indent=2) + '\n')
    if not result.wasSuccessful():
        raise SystemExit(1)


if __name__ == '__main__':
    main()
