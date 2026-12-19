"""Resolve the native LLVM tools and keep every owned link on that toolchain."""
import json
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
from rust_lint_policy import with_owned_rust_lints

TOOLS = {'CC': 'clang', 'CXX': 'clang++', 'LD': 'ld.lld', 'AR': 'llvm-ar',
         'NM': 'llvm-nm', 'READELF': 'llvm-readelf', 'OBJDUMP': 'llvm-objdump',
         'STRIP': 'llvm-strip', 'CLANG_FORMAT': 'clang-format',
         'RUSTC': 'rustc', 'CARGO': 'cargo', 'RUSTFMT': 'rustfmt',
         'CARGO_CLIPPY': 'cargo-clippy', 'CLIPPY_DRIVER': 'clippy-driver',
         'EXTERNAL_GCC': 'gcc', 'OPT': 'opt', 'LLVM_LINK': 'llvm-link',
         'LLVM_DIS': 'llvm-dis', 'LLVM_AS': 'llvm-as', 'LLVM_MODEXTRACT': 'llvm-modextract',
         'LLVM_BCANALYZER': 'llvm-bcanalyzer', 'LLVM_CAT': 'llvm-cat'}
NATIVE_LLVM_VERSION = '23.1.8'

# An inherited environment value is not evidence that this process validated
# the selected tools. Cache only selections checked in this Python process.
_TOOL_CACHE = {}
_LIBCXX_CACHE = {}
_DERIVED = ('IRRALLOC_NATIVE_TARGET', 'IRRALLOC_RUST_TOOL_PROVENANCE',
            'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER',
            'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_AR',
            'IRRALLOC_POLLY_NATIVE_MODE', 'IRRALLOC_POLLY_NATIVE_PLUGIN',
            'IRRALLOC_POLLY_LTO_MODE', 'IRRALLOC_POLLY_LTO_PLUGIN')


def _selection(env):
    names = (*TOOLS, 'PATH', 'RUSTUP_HOME', 'RUSTUP_TOOLCHAIN', 'CARGO_HOME',
             'IRRALLOC_CXX_STDLIB')
    return tuple((name, env.get(name)) for name in names)


def output(command, env):
    result = subprocess.run(command, env=env, text=True, capture_output=True, timeout=30)
    if result.returncode:
        raise SystemExit(result.stdout + result.stderr)
    return result.stdout.strip()


def package_source(path, env):
    """Identify matching distro builds when tool versions omit the Rust commit."""
    path = Path(path).resolve()
    if path.name == 'rustup':
        return None
    if shutil.which('pacman', path=env.get('PATH')):
        owner = subprocess.run(['pacman', '-Qqo', str(path)], env=env, text=True,
                               capture_output=True, timeout=30)
        if owner.returncode == 0 and len(owner.stdout.split()) == 1:
            result = subprocess.run(['pacman', '-Q', owner.stdout.strip()], env=env,
                                    text=True, capture_output=True, timeout=30)
            if result.returncode == 0 and len(result.stdout.split()) == 2:
                return 'pacman:' + result.stdout.strip()
    if shutil.which('rpm', path=env.get('PATH')):
        result = subprocess.run(['rpm', '-qf', '--queryformat', '%{SOURCERPM}', str(path)],
                                env=env, text=True, capture_output=True, timeout=30)
        if result.returncode == 0 and result.stdout.strip() not in ('', '(none)'):
            return 'rpm:' + result.stdout.strip()
    if shutil.which('dpkg-query', path=env.get('PATH')):
        owner = subprocess.run(['dpkg-query', '-S', str(path)], env=env, text=True,
                               capture_output=True, timeout=30)
        if owner.returncode == 0 and len(owner.stdout.splitlines()) == 1:
            package = owner.stdout.rsplit(': ', 1)[0]
            result = subprocess.run(['dpkg-query', '-W', '-f=${source:Package} ${source:Version}', package],
                                    env=env, text=True, capture_output=True, timeout=30)
            if result.returncode == 0 and len(result.stdout.split()) == 2:
                return 'dpkg:' + result.stdout.strip()
    return None


def configure_tools(env, record=None):
    """Set absolute tools, reject other compiler families, and record real versions."""
    selection = _selection(env)
    cached = _TOOL_CACHE.get(selection)
    env.pop('IRRALLOC_TOOLS_READY', None)
    if cached is None:
        if env.get('IRRALLOC_CXX_STDLIB', 'libstdc++') not in ('libstdc++', 'libc++'):
            raise SystemExit('IRRALLOC_CXX_STDLIB must be libstdc++ or libc++')
        for variable, default in TOOLS.items():
            path = shutil.which(env.get(variable, default), path=env.get('PATH'))
            if path is None:
                raise SystemExit('Required tool unavailable: ' + default)
            # Keep Rust's multicall shim spelling; resolving it to rustup changes
            # its operation. Record the real toolchain binary separately below.
            env[variable] = os.path.abspath(path)
        llvm_version = re.escape(NATIVE_LLVM_VERSION)
        for variable in ('CC', 'CXX'):
            version = output([env[variable], '--version'], env)
            if not re.search(rf'\bclang version {llvm_version}(?:\s|$)', version):
                raise SystemExit(f'{variable} requires Clang {NATIVE_LLVM_VERSION}: {version}')
            triple = output([env[variable], '-dumpmachine'], env)
            if not triple.startswith('x86_64-') or 'linux' not in triple:
                raise SystemExit('Native compiler must target x86-64 Linux')
        for variable in ('LD', 'AR', 'NM', 'READELF', 'OBJDUMP', 'STRIP', 'CLANG_FORMAT',
                         'OPT', 'LLVM_LINK', 'LLVM_DIS', 'LLVM_AS', 'LLVM_MODEXTRACT',
                         'LLVM_BCANALYZER', 'LLVM_CAT'):
            if not re.search(rf'(?<![\w.]){llvm_version}(?![\w.])',
                             output([env[variable], '--version'], env)):
                raise SystemExit(f'{variable} requires LLVM {NATIVE_LLVM_VERSION}')
        rust_version = output([env['RUSTC'], '--version'], env)
        if not re.match(r'^rustc 1\.100\.1(?:\s|$)', rust_version):
            raise SystemExit('Rust 1.100.1 is required')
        if not re.match(r'^cargo 1\.100\.1(?:\s|$)', output([env['CARGO'], '--version'], env)):
            raise SystemExit('Cargo 1.100.1 is required')
        target = json.loads(output([env['RUSTC'], '--print', 'target-spec-json',
            '-Z', 'unstable-options', '--target', 'x86_64-unknown-linux-gnu'],
            {**env, 'RUSTC_BOOTSTRAP': '1'}))
        llvm_target = target['llvm-target']
        if (llvm_target not in ('x86_64-unknown-linux-gnu', 'x86_64-pc-linux-gnu')
                or str(target['target-pointer-width']) != '64'):
            raise SystemExit('Unsupported Rust LLVM target: ' + llvm_target)
        env['IRRALLOC_NATIVE_TARGET'] = llvm_target
        commit = re.search(r'\(([0-9a-fA-F]{7,40})(?:\s|\))', rust_version)
        rust_commit = commit[1] if commit else None
        rust_tools = {}
        compiler_source = None
        for variable in ('RUSTFMT', 'CARGO_CLIPPY', 'CLIPPY_DRIVER'):
            if rust_commit and rust_commit in output([env[variable], '--version'], env):
                rust_tools[variable] = dict(method='version-commit', commit=rust_commit)
            else:
                compiler_source = compiler_source or package_source(env['RUSTC'], env)
                source = package_source(env[variable], env)
                if compiler_source is None or source != compiler_source:
                    raise SystemExit(variable + ' must match the selected Rust compiler commit or distro source package')
                rust_tools[variable] = dict(method='distro-source-package', source=source)
        env['IRRALLOC_RUST_TOOL_PROVENANCE'] = json.dumps(rust_tools)
        env['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER'] = env['CC']
        env['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_AR'] = env['AR']
        for role, variable, arguments in [
            ('NATIVE', 'CC', ['-cc1', '-mllvm', '--help-hidden']),
            ('LTO', 'LD', ['-mllvm=--help-hidden']),
        ]:
            help_text = output([env[variable], *arguments], env)
            builtin = re.search(r'^\s+--polly\s', help_text, re.M) is not None
            prefix = Path(env[variable]).resolve().parents[1]
            plugin = next((prefix / directory / 'LLVMPolly.so'
                           for directory in ('lib', 'lib64')
                           if (prefix / directory / 'LLVMPolly.so').is_file()), None)
            env['IRRALLOC_POLLY_' + role + '_MODE'] = (
                'builtin' if builtin else 'plugin' if plugin else 'unavailable')
            env['IRRALLOC_POLLY_' + role + '_PLUGIN'] = str(plugin) if not builtin and plugin else ''
        env.pop('IRRALLOC_LIBCXX_RUNTIME', None)
        cached = {name: env[name] for name in (*TOOLS, *_DERIVED)}
        _TOOL_CACHE[selection] = cached
        _TOOL_CACHE[_selection(env)] = cached
    else:
        env.update(cached)
    if record is not None:
        tools = {}
        for variable in TOOLS:
            path = Path(env[variable])
            resolved = path.resolve()
            if resolved.name == 'rustup':
                resolved = Path(output([str(path.parent / 'rustup'), 'which', path.name], env))
            tools[variable] = dict(path=str(path), resolved=str(resolved),
                                   version=output([str(path), '-vV' if variable == 'RUSTC' else '--version'], env))
        polly = {}
        for role in ('NATIVE', 'LTO'):
            plugin = env['IRRALLOC_POLLY_' + role + '_PLUGIN']
            polly[role.lower()] = dict(mode=env['IRRALLOC_POLLY_' + role + '_MODE'],
                plugin=plugin or None,
                plugin_sha256=hashlib.sha256(Path(plugin).read_bytes()).hexdigest() if plugin else None)
        Path(record).write_text(json.dumps(dict(tools=tools, polly=polly,
            rust_tool_provenance=json.loads(env['IRRALLOC_RUST_TOOL_PROVENANCE']),
            rust_embedded_llvm=tools['RUSTC']['version'].split('LLVM version: ')[-1],
            native_llvm=NATIVE_LLVM_VERSION,
            cxx_standard_library=env.get('IRRALLOC_CXX_STDLIB', 'libstdc++'),
            native_target=env['IRRALLOC_NATIVE_TARGET'],
            external_consumer_exception='verify.py uses GCC and its default linker '
                'for legacy_alloc and typed_object_size'), indent=2) + '\n')
    return env


def libcxx_runtime(env):
    """Locate the selected compiler's libc++ ABI runtime directory."""
    compiler = env['CXX']
    if compiler not in _LIBCXX_CACHE:
        library = Path(output([compiler, '-stdlib=libc++', '-print-file-name=libc++abi.so'], env))
        if not library.is_file():
            raise SystemExit('Selected C++ compiler cannot locate libc++abi.so')
        _LIBCXX_CACHE[compiler] = library.resolve().parent
    return _LIBCXX_CACHE[compiler]


def command_tools(command, env):
    """Resolve tool names and force LLD for native links, including fixtures."""
    configure_tools(env)
    command = list(map(str, command))
    aliases = {name: env[variable] for variable, name in TOOLS.items()}
    aliases.update(nm=env['NM'], readelf=env['READELF'])
    command[0] = aliases.get(command[0], command[0])
    if command[0] == env['RUSTC']:
        return with_owned_rust_lints(command)
    if command[0] in (env['CC'], env['CXX']):
        if not any(flag in command for flag in ('--version', '-dumpmachine')):
            # Combined LTO requires the exact LLVM triple selected by Rust;
            # packaged compilers may use the equivalent pc vendor spelling.
            command += ['--target=' + env['IRRALLOC_NATIVE_TARGET']]
        if not any(flag in command for flag in ('-c', '-S', '-E', '-fsyntax-only', '--version', '-dumpmachine')):
            command += ['--ld-path=' + env['LD']]
        if command[0] == env['CXX'] and env.get('IRRALLOC_CXX_STDLIB') == 'libc++':
            runtime = libcxx_runtime(env)
            command += ['-stdlib=libc++']
            if runtime not in (Path('/usr/lib'), Path('/usr/lib64')) and not any(
                    flag in command for flag in ('-c', '-S', '-E', '-fsyntax-only', '--version', '-dumpmachine')):
                command += ['-L' + str(runtime), '-Wl,--disable-new-dtags,-rpath,' + str(runtime)]
    return command
