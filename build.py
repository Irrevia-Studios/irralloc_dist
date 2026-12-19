#!/usr/bin/env python3
"""Offline build driver using pinned local Rust crates. Exact commands/results are recorded."""
import hashlib, json, os, pathlib, shlex, subprocess, sys, time
from elf_layout import read_layout
from full_lto import convert_archive, inspect_link, prepare_link
from toolchain import configure_tools, command_tools
from process_policy import build_timeout, decoded_output
from validation import allocator_source_hashes, require
from hardening import (TARGET, NORMALIZE, LINK_FLAGS, polly_flags, configure_rust,
                       cxx_assertion_flags, native_bounds_safety_flags)
ROOT=pathlib.Path(__file__).resolve().parent
OUT=pathlib.Path(os.environ.get('BUILD_DIR',str(ROOT/'build'))).resolve()
OUT.mkdir(parents=True,exist_ok=True)
(OUT/'build-complete.json').unlink(missing_ok=True)
source_hashes = allocator_source_hashes(ROOT)
def git_observation(*arguments):
    result = subprocess.run(['git', *arguments],cwd=ROOT,text=True,capture_output=True)
    return result.stdout.strip() if result.returncode == 0 else None
build_source = (json.dumps({
    'revision': git_observation('rev-parse','HEAD'),
    'working_tree': git_observation('status','--porcelain'),
    'sha256': source_hashes,
},indent=2)+'\n').encode()
(OUT/'build-source.json').write_bytes(build_source)
env=os.environ.copy()
env['CARGO_NET_OFFLINE']='true'
env['IRRALLOC_RUST_INVOCATION_LOG']=str(OUT/'rust-invocations.jsonl')
(OUT/'rust-invocations.jsonl').write_text('')
configure_tools(env, OUT/'toolchain.json')
cc=env['CC']
cxx=env.get('CXX','clang++')
records=[]
known=set(__import__('re').findall(r'\("([A-Z_]+)",', (ROOT/'build.rs').read_text()))
known.update(('WERROR','NATIVE','CXX_ALLOCATOR','RUST_UB_CHECKS','POLLY','BOUNDS_SAFETY'))
for key,value in env.items():
    if key.startswith('CONFIG_') and key[7:] not in known:
        raise SystemExit('Unsupported configuration option: '+key)
for key in ('WERROR','NATIVE','CXX_ALLOCATOR','RUST_UB_CHECKS','POLLY','BOUNDS_SAFETY'):
    if env.get('CONFIG_'+key,'false' if key=='RUST_UB_CHECKS' else 'true') not in ('true','false'):
        raise SystemExit('CONFIG_'+key+' must be true/false')
if env.get('CONFIG_CANARY_BACKEND', 'siphash') not in ('siphash', 'chacha', 'xor'):
    raise SystemExit('CONFIG_CANARY_BACKEND must be siphash/chacha/xor')
rust_flags=configure_rust(env,env.get('CONFIG_NATIVE','true')=='true')
profile_dir = env.get('IRRALLOC_PROFILE_DIR')
profile_flags = []
if profile_dir:
    profile_dir = str(pathlib.Path(profile_dir).resolve())
    pathlib.Path(profile_dir).mkdir(parents=True, exist_ok=True)
    # Use one native profiling runtime at the combined link. The rebuilt
    # no_std sysroot has no profiler_builtins; value profiling could allocate
    # recursively inside the allocator, so collect only counters/edges.
    rust_flags += ['-C', 'profile-generate=' + profile_dir,
                   '-Z', 'no-profiler-runtime',
                   '-C', 'llvm-args=-disable-vp',
                   '-C', 'llvm-args=-instrprof-atomic-counter-update-all']
    env['RUSTFLAGS'] = shlex.join(rust_flags)
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(rust_flags)
    profile_flags = ['-fprofile-generate=' + profile_dir, '-fprofile-update=atomic',
                     '-mllvm', '-disable-vp']
(OUT/'hardening.json').write_text(json.dumps({'target':TARGET,'rust_flags':rust_flags,
    'rustc_bootstrap':env.get('RUSTC_BOOTSTRAP'),'native_integer_normalization':NORMALIZE},indent=2)+'\n')
def run(cmd,run_env=None,*,source=None,required=True):
    selected=env if run_env is None else run_env
    cmd=command_tools(cmd,selected)
    start=time.monotonic()
    deadline=build_timeout(selected)
    try:
        result=subprocess.run(cmd,cwd=ROOT,env=selected,text=True,input=source,
            capture_output=True,timeout=deadline)
    except subprocess.TimeoutExpired as error:
        records.append(dict(command=cmd,returncode=None,timed_out=True,timeout_seconds=deadline,
            stdout=decoded_output(error.stdout),stderr=decoded_output(error.stderr),seconds=time.monotonic()-start))
        (OUT/'build-results.json').write_text(json.dumps(records,indent=2)+'\n')
        raise SystemExit('Build command timed out after '+str(deadline)+' seconds: '+shlex.join(cmd)) from error
    records.append({'command':[str(v) for v in cmd],'returncode':result.returncode,'stdout':result.stdout,'stderr':result.stderr,'seconds':time.monotonic()-start})
    (OUT/'build-results.json').write_text(json.dumps(records,indent=2)+'\n')
    if required and result.returncode:
        print(result.stdout+result.stderr,file=sys.stderr);sys.exit(result.returncode)
    if required and result.stderr: print(result.stderr,file=sys.stderr,end='')
    return result
for compiler in (cc,cxx):
    if 'clang' not in run([compiler,'--version']).stdout.lower():
        raise SystemExit('irralloc requires Clang for native compilation')
    triple=run([compiler,'-dumpmachine']).stdout.strip()
    if not triple.startswith('x86_64-') or 'linux' not in triple:
        raise SystemExit('irralloc requires x86-64 Linux native targets')
flags=['-O3','-fPIC','-fvisibility=hidden','-fno-plt','-ffunction-sections','-fdata-sections',
       '-fstack-clash-protection','-D_FORTIFY_SOURCE=3','-D_GNU_SOURCE','-flto=full',NORMALIZE,
       '-fsanitize=cfi,cfi-cast-strict,undefined,bounds,integer','-fsanitize-trap=all','-fno-sanitize-recover=all',
       '-fno-strict-aliasing','-fno-delete-null-pointer-checks','-fno-strict-overflow','-fwrapv',
       '-fomit-frame-pointer','-g0','-fzero-call-used-regs=used','-ftrivial-auto-var-init=zero','-fstrict-flex-arrays=3',
       '-fcf-protection=full','-fstack-protector-all','-Weverything','-Wall','-Wextra','-Wcast-align','-Wcast-qual',
       '-Wwrite-strings','-Wundef',
       # Fixed compiler ABI names and C23/C++17 syntax intentionally exclude
       # reserved-name diagnostics and compatibility with older standards.
       '-Wno-reserved-identifier','-Wno-pre-c11-compat','-Wno-c++98-compat',
       '-Wno-c++98-compat-pedantic']
if env.get('CONFIG_WERROR','true')=='true':flags.append('-Werror')
if env.get('CONFIG_NATIVE','true')=='true':flags.append('-march=native')
flags+=['-I',str(ROOT/'include')]
flags+=polly_flags(env)
flags+=profile_flags
flags+=['-DCONFIG_CXX_ALLOCATOR='+('1' if env.get('CONFIG_CXX_ALLOCATOR','true')=='true' else '0')]
from core_sysroot import rebuild
rust_flags=rebuild(env,OUT,run)
(OUT/'hardening.json').write_text(json.dumps({'target':TARGET,'rust_flags':rust_flags,
    'rustc_bootstrap':env.get('RUSTC_BOOTSTRAP'),'native_integer_normalization':NORMALIZE},indent=2)+'\n')
run(['cargo','build','--release','--frozen','--target',TARGET,'--target-dir',OUT/'rust'])
native_bounds = {}
for language, compiler, standard, source, output, extras in [
    ('c', cc, 'c23', 'native/abi.c', 'abi.o', []),
    ('c++', cxx, 'c++17', 'native/new.cpp', 'new.o',
     [*cxx_assertion_flags(env), '-fvisibility-inlines-hidden']),
]:
    compile_flags = [compiler, '-std=' + standard, *flags, *extras]

    def accepts(candidate):
        probe = run([*compile_flags, *candidate, '-Werror', '-x', language,
                     '-c', '-', '-o', os.devnull],
                    source='typedef int irralloc_bounds_safety_probe;\n', required=False)
        return probe.returncode == 0

    bounds = (native_bounds_safety_flags(language, accepts)
              if env.get('CONFIG_BOUNDS_SAFETY', 'true') == 'true' else [])
    native_bounds[language] = bounds
    run([*compile_flags, *bounds, '-c', ROOT/source, '-o', OUT/output])
archive=convert_archive(OUT/'rust'/TARGET/'release/libirralloc_rust.a',OUT/'full-lto',env)
production=env.get('CONFIG_RUST_UB_CHECKS','false')=='false'
linked=OUT/('libirralloc.test.so' if production else 'libirralloc.so')
link=prepare_link(linked)
run([cxx,'-shared','-fPIC','-fuse-ld=lld','-flto=full',NORMALIZE,'-fsanitize=cfi,cfi-cast-strict,undefined,bounds,integer','-fsanitize-trap=all',
     *profile_flags[:2], '-Wl,--save-temps,--strip-debug',
     *LINK_FLAGS,*polly_flags(env,link=True),
     "-Wl,--undefined=irralloc_internal_layout",
     '-Wl,--version-script='+str(ROOT/'native/exports.map'),
     OUT/'abi.o',OUT/'new.o',
     '-Wl,--whole-archive',archive,'-Wl,--no-whole-archive','-lpthread','-ldl','-lm','-o',linked])
lto=inspect_link(linked,env,link=link,require_register_zeroing=True)
(OUT/'full-lto.json').write_text(json.dumps(lto,indent=2)+'\n')
if production:
    run([env['STRIP'],'--strip-all','-o',OUT/'libirralloc.so',linked])
(OUT/'layout.json').write_text(json.dumps(read_layout(linked,env),indent=2)+'\n')
(OUT/'native-policy.json').write_text(json.dumps({'flags':flags,'link_flags':LINK_FLAGS,
    'polly_link_flags':polly_flags(env,link=True),'production_strip_all':production,
    'private_symbols':str(linked),'bounds_safety_flags':native_bounds},indent=2)+'\n')
configuration = (json.dumps({k:v for k,v in env.items() if k.startswith('CONFIG_')},indent=2)+'\n').encode()
(OUT/'configuration.json').write_bytes(configuration)
(OUT/'profiling.json').write_text(json.dumps({'directory': profile_dir,
    'kind': 'llvm-ir' if profile_dir else None, 'atomic_counters': bool(profile_dir),
    'value_profiling': False},indent=2)+'\n')
require(allocator_source_hashes(ROOT) == source_hashes,
        'Allocator build inputs changed during compilation. Rebuild before verification.')
complete = dict(complete=True, rust_flags=rust_flags, lto='deferred-full',
                binary_sha256=hashlib.sha256((OUT/'libirralloc.so').read_bytes()).hexdigest(),
                configuration_sha256=hashlib.sha256(configuration).hexdigest(),
                source_sha256=hashlib.sha256(build_source).hexdigest(),
                header_sha256=source_hashes['include/irralloc.h'])
completion = OUT/'build-complete.json.tmp'
completion.write_text(json.dumps(complete, indent=2)+'\n')
completion.replace(OUT/'build-complete.json')
print(OUT/'libirralloc.so')
