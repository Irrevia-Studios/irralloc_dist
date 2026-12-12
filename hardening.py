"""Shared, mandatory Rust hardening for builds and independent fixtures."""
import os, pathlib, secrets, shlex
from toolchain import configure_tools

TARGET = 'x86_64-unknown-linux-gnu'

def configuration_environment(env, configuration):
    """Restore only the completed build's options before any verification rebuild."""
    result = {key: value for key, value in env.items() if not key.startswith('CONFIG_')}
    result.update(configuration)
    configure_tools(result)
    return result

# Each standard library consumes its own macro; the other is inert.
# libstdc++ debug containers are excluded because they change container ABI.
def cxx_assertion_flags(env):
    mode = 'DEBUG' if env.get('CONFIG_RUST_UB_CHECKS', 'false') == 'true' else 'FAST'
    return ['-D_GLIBCXX_ASSERTIONS',
            '-D_LIBCPP_HARDENING_MODE=_LIBCPP_HARDENING_MODE_' + mode]


def native_bounds_safety_flags(language, accepts):
    """Select flags accepted together by one native language frontend."""
    stable = ['-fbounds-safety']
    flags = stable if accepts(stable) else []
    for experimental in (['-fexperimental-bounds-safety'],
                         ['-Xclang', '-fexperimental-bounds-safety']):
        if accepts([*flags, *experimental]):
            return [*flags, *experimental]
    if flags or language != 'c':
        return flags
    annotations = ['-fexperimental-bounds-safety-attributes']
    return annotations if accepts(annotations) else []


# Test builds retain Rust's available unsafe-precondition checks. The two
# additional switches cover invalid initialization and const evaluation.
# core gates some pointer checks on cfg(debug_assertions), independently of
# -Zub-checks; retain those assertions without changing the optimization level.
RUST_UB_FLAGS = [
    '-C', 'debug-assertions=yes',
    '-Z', 'ub-checks=yes', '-Z', 'strict-init-checks=yes',
    '-Z', 'extra-const-ub-checks=yes',
]
RUST_RELEASE_FLAGS = [
    '-Z', 'location-detail=none',
    '-C', 'debug-assertions=no',
    '-Z', 'ub-checks=no', '-Z', 'strict-init-checks=no',
    '-Z', 'extra-const-ub-checks=no',
]
# Host tools/oracles link the installed std and do not ship in the allocator.
# Rust CFI requires a separately instrumented sysroot; linker-plugin LTO also
# requires the allocator's Clang/LLD final link. Use Rust fat LTO for these tools.
HOST_RUST_FLAGS = [
    '-C', 'opt-level=3', '-C', 'relocation-model=pic', '-C', 'lto=fat',
    '-C', 'force-frame-pointers=no',
    '-C', 'codegen-units=1', '-C', 'embed-bitcode=yes', '-C', 'panic=abort',
    '-C', 'debuginfo=0', '-C', 'strip=debuginfo', '-C', 'overflow-checks=yes',
    '-C', 'split-debuginfo=off',
    '-Z', 'default-visibility=hidden', '-Z', 'plt=no',
    '-Z', 'function-sections=yes', '-Z', 'stack-protector=all',
    '-Z', 'cf-protection=full',
]
RUST_FLAGS = [
    '--cfg', 'chacha20_backend="soft"',
    '--cfg', 'poly1305_backend="soft"',
    '-C', 'opt-level=3', '-C', 'debuginfo=0', '-C', 'strip=debuginfo',
    '-C', 'split-debuginfo=off',
    '-C', 'overflow-checks=yes', '-C', 'panic=abort', '-C', 'relocation-model=pic',
    '-C', 'force-frame-pointers=no',
    # Full cross-language LTO runs once in Clang/LLD. A Rust-only fat LTO
    # prematurely lowers CFI before native callback targets are visible.
    '-C', 'lto=off', '-C', 'codegen-units=1', '-C', 'embed-bitcode=yes',
    '-C', 'linker-plugin-lto', '-Z', 'sanitizer=cfi',
    '-Z', 'sanitizer-cfi-normalize-integers=yes', '-Z', 'cf-protection=full',
    '-Z', 'default-visibility=hidden', '-Z', 'plt=no',
    '-Z', 'function-sections=yes', '-Z', 'stack-protector=all',
]
NORMALIZE = '-fsanitize-cfi-icall-experimental-normalize-integers'
POLLY_OPTIONS = ['-polly', '-polly-run-dce', '-polly-run-inliner',
                 '-polly-ast-use-context', '-polly-vectorizer=stripmine',
                 '-polly-invariant-load-hoisting']
LINK_FLAGS = ['-Wl,--gc-sections,-z,defs,-z,relro,-z,now,-z,nodlopen,-z,text',
              '-Wl,--fatal-warnings,--as-needed,-O3,--sort-common',
              '-Wl,-z,noexecstack,-z,retpolineplt,-z,shstk,-z,pack-relative-relocs']


def polly_flags(env, link=False):
    if env.get('CONFIG_POLLY', 'true') == 'false':
        return []
    configure_tools(env)
    role = 'LTO' if link else 'NATIVE'
    mode = env['IRRALLOC_POLLY_' + role + '_MODE']
    if mode == 'unavailable':
        raise SystemExit('Selected LLVM tools require an installed matching LLVMPolly.so')
    plugin = env['IRRALLOC_POLLY_' + role + '_PLUGIN']
    if link:
        # LLD parses -mllvm before loading new-PM pass plugins. The early load
        # registers Polly options; the pass-plugin load registers its pipeline.
        load = ['-Wl,-mllvm=-load=' + plugin, '-Wl,--load-pass-plugin=' + plugin] if plugin else []
        return [*load, *['-Wl,-mllvm=' + option for option in POLLY_OPTIONS]]
    load = ['-fpass-plugin=' + plugin] if plugin else []
    return [*load, *[part for option in POLLY_OPTIONS for part in ('-mllvm', option)]]


def rust_ub_flags(env):
    value = env.get('CONFIG_RUST_UB_CHECKS', 'false')
    if value not in ('true', 'false'):
        raise SystemExit('CONFIG_RUST_UB_CHECKS must be true/false')
    return RUST_UB_FLAGS if value == 'true' else RUST_RELEASE_FLAGS


def host_rust_flags(env):
    configure_tools(env)
    return [*HOST_RUST_FLAGS, *rust_ub_flags(env), '-C', 'linker=' + env['CC'],
            '-C', 'link-arg=--ld-path=' + env['LD'],
            '-C', 'link-arg=-Wl,-z,noexecstack,--fatal-warnings']


def configure_rust(env, native):
    configure_tools(env)
    policy = pathlib.Path(__file__).resolve().parent / 'rustc_policy.py'
    if not policy.is_file() or not os.access(policy, os.X_OK):
        raise SystemExit('rustc_policy.py must retain its executable source/archive mode')
    env['RUSTC_WRAPPER'] = str(policy)
    # Cargo's environment can override profile.release.incremental. The
    # combined-LTO allocator build deliberately never uses incremental codegen.
    env['CARGO_INCREMENTAL'] = '0'
    for name in ('CFLAGS', 'CXXFLAGS', 'LDFLAGS', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS'):
        if 'sanitize-cfi-cross-dso' in env.get(name, ''):
            raise SystemExit('Cross-DSO CFI is unsupported by irralloc')
    # The requested -Z options are experimental on this pinned stable compiler.
    # Keep target flags off Cargo's host build script via an explicit --target.
    env.setdefault('RUSTC_BOOTSTRAP', '1')
    encoded = env.get('CARGO_ENCODED_RUSTFLAGS')
    flags = encoded.split('\x1f') if encoded else shlex.split(env.get('RUSTFLAGS', ''))
    seed = env.setdefault('IRRALLOC_LAYOUT_SEED', str(secrets.randbits(64)))
    if not seed.isascii() or not seed.isdecimal() or int(seed) >= 1 << 64:
        raise SystemExit('IRRALLOC_LAYOUT_SEED must be an unsigned 64-bit integer')
    required = (['-C', 'target-cpu=native'] if native else [])
    required += [*RUST_FLAGS, *rust_ub_flags(env),
                 '-Z', 'randomize-layout=yes', '-Z', 'layout-seed=' + seed]
    # Reapplying this exact configuration preserves custom flags without
    # appending the mandatory policy again. Never trust an inherited ready bit.
    if flags[-len(required):] != required:
        flags += required
    env['RUSTFLAGS'] = shlex.join(flags)
    # Cargo prefers encoded flags if both variables exist; keep them identical.
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    return flags
