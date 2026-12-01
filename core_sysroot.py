"""Build the pinned local core and pure-Rust compiler_builtins without registry resolution."""
import json, pathlib, shlex
from hardening import TARGET, host_rust_flags


def rebuild(env, out, run):
    host_flags = host_rust_flags(env)
    rustc = env.get('RUSTC', 'rustc')
    installed = pathlib.Path(run([rustc, '--print', 'sysroot']).stdout.strip())
    library = installed / 'lib/rustlib/src/rust/library'
    core = library / 'core/src/lib.rs'
    builtins = library / 'compiler-builtins/compiler-builtins'
    if not core.is_file() or not (builtins / 'build.rs').is_file():
        raise SystemExit('Matching local rust-src with compiler-builtins is required')
    sysroot = out / 'core-sysroot'
    libs = sysroot / 'lib/rustlib' / TARGET / 'lib'
    libs.mkdir(parents=True, exist_ok=True)
    flags = env['CARGO_ENCODED_RUSTFLAGS'].split('\x1f')
    common = ['--edition=2024', '--crate-type=rlib', '--target', TARGET,
              '-C', 'opt-level=3', '-C', 'panic=abort', '-C', 'relocation-model=pic', *flags]
    run([rustc, '--crate-name', 'core', core, *common, '-o', libs/'libcore.rlib'])
    features = ['arch', 'compiler-builtins', 'unmangled-names']
    feature_flags = [part for name in features for part in ['--cfg', f'feature="{name}"']]
    builder = sysroot / 'builtins-build'
    run([rustc, '--edition=2024', *host_flags, *feature_flags,
         builtins/'build.rs', '-o', builder])
    build_env = env.copy()
    build_env.update(TARGET=TARGET, HOST=TARGET, OPT_LEVEL='3',
                     CARGO_MANIFEST_DIR=str(builtins), OUT_DIR=str(sysroot))
    for name in features:
        build_env['CARGO_FEATURE_'+name.upper().replace('-', '_')] = '1'
    cfg = run([rustc, '--print', 'cfg', '--target', TARGET, *flags]).stdout
    values = {}
    for line in cfg.splitlines():
        name, sep, value = line.partition('=')
        values.setdefault(name, []).append(value.strip('"') if sep else '1')
    for name, value in values.items():
        build_env['CARGO_CFG_'+name.upper()] = ','.join(value)
    directives = run([builder], run_env=build_env).stdout
    extra = ['--check-cfg', 'cfg(feature, values(any()))', '--check-cfg', 'cfg(test)']
    for line in directives.splitlines():
        if not line.startswith('cargo:'): continue
        key, sep, value = line[6:].lstrip(':').partition('=')
        if key == 'rustc-cfg': extra += ['--cfg', value]
        elif key == 'rustc-check-cfg': extra += ['--check-cfg', value]
        elif key.startswith('rustc-link-'):
            raise SystemExit('Unexpected native dependency in pure-Rust compiler_builtins')
    run([rustc, '--crate-name', 'compiler_builtins', builtins/'src/lib.rs', *common,
         *feature_flags, *extra, '--extern', 'core='+str(libs/'libcore.rlib'),
         '--sysroot', sysroot, '-o', libs/'libcompiler_builtins.rlib'], run_env=build_env)
    flags += ['--sysroot', str(sysroot)]
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    env['RUSTFLAGS'] = shlex.join(flags)
    (out/'core-sysroot.json').write_text(json.dumps({
        'rustc': run([rustc, '-vV']).stdout, 'source': str(library),
        'target': TARGET, 'flags': flags, 'host_flags': host_flags,
        'build_directives': directives,
    }, indent=2)+'\n')
    return flags
