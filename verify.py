#!/usr/bin/env python3
"""Independent contract fixtures; all child processes have time limits."""
import argparse, ctypes, json, os, pathlib, signal, struct, subprocess, sys, time, shutil, shlex
from elf_layout import allocated_sections, read_layout, fixture_defines
from full_lto import convert_archive
from toolchain import command_tools, libcxx_runtime
from process_policy import decoded_output, limit_core_dumps
from validation import completed_build, require
from hardening import TARGET, NORMALIZE, host_rust_flags, configure_rust, cxx_assertion_flags, configuration_environment
ROOT=pathlib.Path(__file__).resolve().parent
parser=argparse.ArgumentParser()
parser.add_argument('--build-dir',default=str(ROOT/'build'))
args=parser.parse_args()
OUT=pathlib.Path(args.build_dir).resolve()
LIB=OUT/'libirralloc.so'
configuration,_,build_marker=completed_build(OUT)
FIX=OUT/'fixtures';FIX.mkdir(exist_ok=True)
REPORT=OUT/'verification-results.json'
env=os.environ.copy()
env['CARGO_NET_OFFLINE']='true'
env['IRRALLOC_RUST_INVOCATION_LOG']=str(OUT/'rust-invocations.jsonl')
env=configuration_environment(env,configuration)
HOST_RUST_FLAGS=host_rust_flags(env)
libc=ctypes.CDLL(None,use_errno=True)
libc.pkey_alloc.argtypes=[ctypes.c_uint,ctypes.c_uint]
libc.pkey_alloc.restype=ctypes.c_int
libc.pkey_free.argtypes=[ctypes.c_int]
libc.pkey_free.restype=ctypes.c_int
libc.mmap.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.c_int,ctypes.c_int,ctypes.c_int,ctypes.c_long]
libc.munmap.argtypes=[ctypes.c_void_p,ctypes.c_size_t]
libc.munmap.restype=ctypes.c_int
libc.prctl.argtypes=[ctypes.c_int]
libc.prctl.restype=ctypes.c_int
key=libc.pkey_alloc(0,0);pkey_error=ctypes.get_errno()
if key>=0:libc.pkey_free(key)
libc.mmap.restype=ctypes.c_void_p
mapping=libc.mmap(None,4096,3,0x22,-1,0)
if mapping in (None,ctypes.c_void_p(-1).value):
    raise SystemExit('Capability probe mmap failed')
name=ctypes.create_string_buffer(b'allocator-verification')
label_result=libc.prctl(ctypes.c_int(0x53564d41),ctypes.c_ulong(0),ctypes.c_void_p(mapping),ctypes.c_size_t(4096),ctypes.cast(name,ctypes.c_void_p))
label_error=ctypes.get_errno();libc.munmap(ctypes.c_void_p(mapping),ctypes.c_size_t(4096))
capabilities={'pkey_available':key>=0,'pkey_errno':pkey_error if key<0 else 0,'labels_available':label_result==0,'labels_errno':label_error if label_result else 0}
def boolean(name,default):return configuration.get('CONFIG_'+name,str(default).lower())=='true'
configure_rust(env,boolean('NATIVE',True))
rust_flags=json.loads((OUT/'hardening.json').read_text())['rust_flags']
env['CARGO_ENCODED_RUSTFLAGS']='\x1f'.join(rust_flags)
env['RUSTFLAGS']=shlex.join(rust_flags)
maximum=131072 if boolean('EXTENDED_SIZE_CLASSES',True) else 16384
canary=8 if boolean('SLAB_CANARY',True) else 0
table_bytes=(int(configuration.get('CONFIG_CLASS_REGION_SIZE',34359738368))//4096+4095)&~4095
private=OUT/'libirralloc.test.so' if not boolean('RUST_UB_CHECKS',False) else LIB
layout=read_layout(private,env)
require(layout==json.loads((OUT/'layout.json').read_text()), "Validation failed: layout==json.loads((OUT/'layout.json').read_text())")
table_limit=1<<((table_bytes//layout['region_size']).bit_length()-1)
large_count=min(420,table_limit//2)
defines=[f'-DTEST_N_ARENA={configuration.get("CONFIG_N_ARENA", "4")}',f'-DTEST_CLASS_REGION_SIZE={configuration.get("CONFIG_CLASS_REGION_SIZE", "34359738368")}',f'-DTEST_CANARY={canary}',f'-DTEST_MAX_SMALL={maximum}',f'-DTEST_LARGE_OBJECTS={large_count}',f'-DTEST_STATS={int(boolean("STATS",False))}',f'-DTEST_DEBUG={int(boolean("RUST_UB_CHECKS",False))}',f'-DTEST_TRUSTED_CANARY_SAMPLE_RATE={configuration.get("CONFIG_TRUSTED_CANARY_SAMPLE_RATE", "10000")}']
defines+=fixture_defines(layout)
defines += [f'-DTEST_LABEL={int(boolean("LABEL_MEMORY",False) and capabilities["labels_available"])}']
guarded_slots=int(configuration.get('CONFIG_GUARDED_SLOTS',128))
defines += [f'-DTEST_GUARDED_SLOTS={guarded_slots}']
defines += [f'-DTEST_ISOLATION={int(int(configuration.get("CONFIG_ISOLATED_TYPES_MAX",16))>0 and int(configuration.get("CONFIG_ISOLATED_VA_BUDGET",67108864))>=67108864)}']
limit_core_dumps()
records=[]
def run(cmd,expected=0,diagnostic=None,extra_env=None,timeout=60,label=None):
    command=command_tools(cmd,env);start=time.monotonic();child_env=env.copy();child_env.update(extra_env or {})
    try:
        r=subprocess.run(command,cwd=ROOT,env=child_env,text=True,capture_output=True,timeout=timeout)
        code=r.returncode;stdout=r.stdout;stderr=r.stderr
        if isinstance(expected,dict):
            wanted=expected.get(code)
            ok=code in expected and (wanted is None or wanted in stderr)
        else:ok=code==expected and (diagnostic is None or diagnostic in stderr)
    except subprocess.TimeoutExpired as e:
        code=None;stdout=decoded_output(e.stdout);stderr=decoded_output(e.stderr);ok=False
    records.append(dict(label=label or pathlib.Path(command[0]).name,command=command,expected=expected,
                        returncode=code,passed=ok,stdout=stdout,stderr=stderr,seconds=time.monotonic()-start))
    save_report()
    print(('PASS ' if ok else 'FAIL ')+(label or ' '.join(command[-2:])),flush=True)
    if not ok:raise SystemExit(f'Failure: {command}: expected {expected}, got {code}\n{stderr}')
    return stdout
def save_report():
    REPORT.write_text(json.dumps(dict(configuration=configuration,capabilities=capabilities,
                                      binary_sha256=build_marker['binary_sha256'],checks=records),indent=2)+'\n')
lto_record=json.loads((OUT/'full-lto.json').read_text())
conversion=json.loads((OUT/'full-lto/conversion.json').read_text())
import hashlib
require(lto_record['complete'] and lto_record['regular_full_lto'] and lto_record['mode']=='deferred-full', "Validation failed: lto_record['complete'] and lto_record['regular_full_lto'] and lto_record['mode']=='deferred-full'")
require(hashlib.sha256(private.read_bytes()).hexdigest()==lto_record['binary_sha256'], "Validation failed: hashlib.sha256(private.read_bytes()).hexdigest()==lto_record['binary_sha256']")
require(hashlib.sha256(pathlib.Path(lto_record['module']).read_bytes()).hexdigest()==lto_record['sha256'], "Validation failed: hashlib.sha256(pathlib.Path(lto_record['module']).read_bytes()).hexdigest()==lto_record['sha256']")
require(isinstance(lto_record.get('link_freshness'),dict),
        'Rebuild before verification: full-LTO link_freshness evidence is missing')
freshness=lto_record['link_freshness']
require({'binary_mtime_ns','module_mtime_ns','started_ns'} <= freshness.keys(),
        'Rebuild before verification: full-LTO link_freshness evidence is incomplete')
require(min(freshness['binary_mtime_ns'],freshness['module_mtime_ns'])>=freshness['started_ns'], "Validation failed: min(freshness['binary_mtime_ns'],freshness['module_mtime_ns'])>=freshness['started_ns']")
require(min(private.stat().st_mtime_ns,pathlib.Path(lto_record['module']).stat().st_mtime_ns)>=freshness['started_ns'], "Validation failed: min(private.stat().st_mtime_ns,pathlib.Path(lto_record['module']).stat().st_mtime_ns)>=freshness['started_ns']")
require(conversion['complete'] and conversion['members'], "Validation failed: conversion['complete'] and conversion['members']")
require(hashlib.sha256(pathlib.Path(conversion['output']).read_bytes()).hexdigest()==conversion['output_sha256'], "Validation failed: hashlib.sha256(pathlib.Path(conversion['output']).read_bytes()).hexdigest()==conversion['output_sha256']")
require(all(m['type_attachments_preserved'] and m['protection_flags_preserved'] and m['protection_intrinsics_preserved'] for m in conversion['members']), "Validation failed: all(m['type_attachments_preserved'] and m['protection_flags_preserved'] and m['protection_intrinsics_preserved'] for m in conversion['members'])")
records.append(dict(label='deferred full-LTO module and archive provenance verified',passed=True))
def compile_fixture(cc,name,cpp=False,shared=False,link=True,variant='',extra_flags=()):
    target=FIX/(name+('-'+variant if variant else '')+('.so' if shared else '-'+pathlib.Path(cc).name))
    source=ROOT/'tests'/(name+('.cpp' if cpp else '.c'))
    cmd=[cc,'-std=c++17' if cpp else '-std=c17','-O2','-fno-builtin','-Wall','-Wextra','-I',ROOT/'include',*defines]
    if cpp:cmd+=['-fsized-deallocation', *cxx_assertion_flags(env)]
    cmd+=list(extra_flags)
    if shared:cmd+=['-shared','-fPIC']
    else:cmd+=['-fPIE','-pie']
    cmd+=[source]
    if link:
        cmd += [LIB, '-Wl,-rpath,' + str(OUT), '-lpthread', '-ldl']
        if cc == env['EXTERNAL_GCC'] and env.get('IRRALLOC_CXX_STDLIB') == 'libc++':
            # GNU ld needs this search path for libc++abi's libunwind dependency.
            cmd += ['-Wl,-rpath-link,' + str(libcxx_runtime(env))]
    cmd+=['-o',target];run(cmd,label='compile '+name+' '+pathlib.Path(cc).name);return target
cc=env.get('CC','clang');cxx=env.get('CXX','clang++')
contracts=compile_fixture(cc,'contracts')
if boolean('ENFORCE_METADATA',False) and not capabilities['pkey_available']:
    run([contracts],expected=-signal.SIGABRT,diagnostic='requested metadata sealing unavailable',label='unavailable metadata sealing fails closed')
    run(['cargo','rustc','--release','--offline','--target',TARGET,'--target-dir',OUT/'rust','--','-D','warnings'],label='sealed configuration compiler warnings',timeout=180)
    print('Hardware sealing unavailable; startup rejection verified, hardware path unvalidated.')
    sys.exit(0)
padding=compile_fixture(cc,'padding')
run([padding],label='requested bounds, padding initialization and reference-held resize')
run([padding,'compiler'],label='counted owners retain shared resized tails until final release')
label_warning='mapping labels unavailable' if boolean('LABEL_MEMORY',False) and not capabilities['labels_available'] else None
run([contracts],diagnostic=label_warning,label='C allocation contracts')
reuse_bench=compile_fixture(cc,'reuse_bench')
for mode in range(3):
    run([reuse_bench,mode,16,1,64,64],label=f'reuse benchmark fixture mode {mode} smoke')
status_bench=compile_fixture(cc,'status_bench')
for mode in range(2):
    run([status_bench,mode,4096],label=f'status query benchmark mode {mode} smoke')
assurances=compile_fixture(cc,'access_assurances')
for mode in ('basic','race','compiler','fork'):
    run([assurances,mode],label='compiler access assurances '+mode,timeout=90)
trusted=compile_fixture(cc,'trusted_access')
for mask in range(8):
    for mode in ('free','query','realloc','move','alias','fork','metadata'):
        run([trusted,mode,mask],label=f'access claims {mask} preserve typed '+mode)
    if mask & 2 == 0:
        run([trusted,'reference',mask],label=f'access claims {mask} preserve counted references')
    else:
        for mode in ('ref-inc','ref-dec','generic-ref','allowance'):
            for placement in ('compiler','large'):
                run([trusted,mode,mask,placement],expected=-signal.SIGABRT,
                    diagnostic='compiler-assured lifetime' if mode!='allowance' else 'refcount allowance contradicts',
                    label=f'lifetime claim {mask} forbids {mode} '+placement)
    if mask & 4:
        for mode in ('generic-free','generic-realloc','generic-overflow','generic-query',
                     'generic-object','generic-fast','generic-describe','generic-canonical',
                     'generic-assurances','unknown-alias'):
            for placement in ('compiler','large'):
                run([trusted,mode,mask,placement],expected=-signal.SIGABRT,
                    diagnostic='usage coverage requires a known typed allocator operation',
                    label=f'coverage claim {mask} rejects {mode} '+placement)
        if mask & 2 == 0:
            run([trusted,'generic-ref',mask],expected=-signal.SIGABRT,
                diagnostic='usage coverage requires a known typed allocator operation',
                label=f'coverage claim {mask} rejects generic references')
            run([trusted,'ref-wrong',mask],expected=-signal.SIGABRT,diagnostic='type mismatch',
                label=f'coverage claim {mask} overrides reference mismatch tolerance')
            run([trusted,'allowance',mask],expected=-signal.SIGABRT,diagnostic='refcount allowance contradicts',
                label=f'coverage claim {mask} forbids opaque bypass allowances')
run([trusted,'free',7,'compiler'],label='lifetime claim overrides process counted-owner baseline')
run([trusted,'flags',0],label='privileged flags are independent, immutable and inherited')
if canary:
    for mask in range(7):
        for mode in ('free','query','realloc','move','alias'):
            run([trusted,'corrupt-'+mode,mask],expected=-signal.SIGABRT,diagnostic='canary corrupted',
                label=f'partial access claims {mask} retain active canary {mode}')
    for mode in ('generic','unselected','late','alias-source'):
        run([trusted,'corrupt-'+mode,7],expected=-signal.SIGABRT,diagnostic='canary corrupted',
            label='access claims cannot bless '+mode+' storage')
    for placement in ('privileged-opt-out','activate-late'):
        run([trusted,'corrupt-free',7,placement],expected=-signal.SIGABRT,diagnostic='canary corrupted',
            label='privileged opt-out restores full checks '+placement)
    for placement in ('privileged','compiler'):
        run([trusted,'lottery',7,placement],expected=-signal.SIGABRT,diagnostic='canary corrupted',
            label='complete access claims retain lottery detection '+placement,timeout=90)
    if int(configuration.get('CONFIG_TRUSTED_CANARY_SAMPLE_RATE',10000))==1:
        for mode in ('free','query','realloc','move','alias'):
            run([trusted,'corrupt-'+mode,7],expected=-signal.SIGABRT,diagnostic='canary corrupted',
                label='rate-one trusted canary '+mode)
for mode,diagnostic in (('mismatch','type mismatch'),('sized','sized deallocation mismatch'),
                        ('interior','allocation pointer')):
    run([trusted,mode,7],expected=-signal.SIGABRT,diagnostic=diagnostic,
        label='complete access claims retain '+mode+' validation')
if int(configuration.get('CONFIG_ISOLATED_TYPES_MAX',16))>0 and int(configuration.get('CONFIG_ISOLATED_VA_BUDGET',67108864))>=67108864:
    run([assurances,'isolated'],label='compiler assurances and private regions are independent')
    run([trusted,'metadata',7,'private'],label='private-region coverage-enforced queries')
segregation=compile_fixture(cc,'type_segregation')
run([segregation],label='permanent type segregation, arena collisions, trim and fork')
run([segregation,'threads'],label='concurrent typed slab ownership and reference-held realloc')
run([segregation,'arena-shards'],label='shared typed identity uses thread arenas and cross-thread free')
cpp_checks=compile_fixture(cxx,'cxx_checks',cpp=True)
cpp_function_checks=compile_fixture(cxx,'cxx_checks',cpp=True,variant='function',
    extra_flags=('-fsanitize=function','-fsanitize-trap=function','-fno-sanitize-recover=function'))
cpp_library=run([cpp_checks],label='tagged bad_alloc, nothrow and application new_handler exceptions').strip()
run([cpp_function_checks],label='function-instrumented application handlers return and throw normally')
run([cpp_function_checks,'function','mismatch'],expected=-signal.SIGILL,
    label='application function sanitizer still traps an incompatible callback')
cpp_assert_signal=signal.SIGILL if cpp_library=='libc++' and not boolean('RUST_UB_CHECKS',False) else signal.SIGABRT
run([cpp_checks,'bounds'],expected=-cpp_assert_signal,label='selected C++ standard-library bounds assertion')
typed_aligned=compile_fixture(cc,'typed_aligned')
typed_delete=compile_fixture(cxx,'typed_delete',cpp=True)
for mask in range(8):
    run([typed_aligned,'positive',mask],label=f'typed aligned allocation and sized free policy {mask}')
    run([typed_delete,'positive',mask],label=f'all typed C++ delete forms policy {mask}')
if int(configuration.get('CONFIG_ISOLATED_TYPES_MAX',16))>0 and int(configuration.get('CONFIG_ISOLATED_VA_BUDGET',67108864))>=67108864:
    for mask in (0,7):
        run([typed_aligned,'isolated',mask],label=f'isolated typed aligned API policy {mask}')
run([typed_aligned,'errors'],label='typed aligned allocation failures preserve output and errno')
for n in (0,500,300001):
    for mode in ('wrong-sized','wrong-aligned','size','aligned-size','aligned-geometry'):
        run([typed_aligned,mode,0,n],expected=-signal.SIGABRT,
            diagnostic='fatal allocator error:',label=f'typed C rejects {mode} {n}')
    for mode in ('unknown-sized','unknown-aligned','generic-aligned','generic-posix','generic-sized'):
        run([typed_aligned,mode,0,n],label=f'typed C compatibility {mode} {n}')
        run([typed_aligned,mode,1,n],expected=-signal.SIGABRT,
            diagnostic='type mismatch',label=f'typed C strict rejection {mode} {n}')
    for form in range(12):
        run([typed_delete,'wrong',0,form,n],expected=-signal.SIGABRT,
            diagnostic='free type mismatch',label=f'typed C++ delete identity rejection {form} {n}')
        run([typed_delete,'unknown',1,form,n],expected=-signal.SIGABRT,
            diagnostic='free type mismatch',label=f'typed C++ delete strict rejection {form} {n}')
    for form in (2,3,8,9):
        run([typed_delete,'size',0,form,n],expected=-signal.SIGABRT,
            diagnostic='sized deallocation mismatch',label=f'typed C++ sized delete geometry {form} {n}')
    for form in range(6,12):
        run([typed_delete,'alignment',0,form,n],expected=-signal.SIGABRT,
            diagnostic='deallocation',label=f'typed C++ aligned delete geometry {form} {n}')
run([contracts,'threads'],label='thread and fork ownership',timeout=90)
if maximum > 16384:
    trim_result=compile_fixture(cc,'trim_result')
    run([trim_result],label='trim reports purged one-slot quarantine and preserves errno')
startup_query=compile_fixture(cc,'startup_query')
run([startup_query],label='pre-constructor foreign fast-size sentinel and errno')
malloc_info_options=compile_fixture(cc,'malloc_info_options')
run([malloc_info_options],label='glibc malloc_info option result and explicit API error contract')
bootstrap_shim=compile_fixture(cc,'bootstrap_shim',shared=True,link=False)
bootstrap_fork=compile_fixture(cc,'bootstrap_fork')
for phase in ['policy-writer','cold-seed','cold-map','registered']:
    run([bootstrap_fork],extra_env={'LD_PRELOAD':str(bootstrap_shim),'FIXTURE_BOOTSTRAP_PHASE':phase},
        label='fork during initialization '+phase,timeout=30)
for name in ['interior-realloc','freed-realloc','type-mismatch','strict-default-mismatch','strict-switch','sized-mismatch','zero-sized-mismatch','double-free']:
    run([contracts,name],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',label=name)
if canary:run([contracts,'canary-realloc'],expected=-signal.SIGABRT,diagnostic='canary corrupted',label='canary-realloc')
if (boolean('WRITE_AFTER_FREE_CHECK',True)
        and all(configuration.get('CONFIG_'+name) == '0' for name in (
            'SLAB_QUARANTINE_RANDOM_LENGTH', 'SLAB_QUARANTINE_QUEUE_LENGTH'))):
    run([contracts,'write-after-free'],expected=-signal.SIGABRT,
        diagnostic='detected write after free',label='write-after-free on deterministic reuse')
for name in ['zero-access','large-uaf']:run([contracts,name],expected=-signal.SIGSEGV,label=name)
run([contracts,'zero-alignment'],label='zero alignment error')
policy=compile_fixture(cc,'free_policy')
for mode in ['compatible','locked-off','locked-on','race-mixed','race-off','race-on']:
    run([policy,mode],label='free policy '+mode,timeout=90)
policy_failures=[
    'wrong-small','wrong-large','wrong-checked','strict-wrong-small','strict-wrong-large',
    'to-untyped-small','to-untyped-large','to-untyped-malloc','to-untyped-calloc',
    'to-untyped-descriptor','to-untyped-checked','to-untyped-zero-digest',
    'strict-to-untyped-small','strict-to-untyped-large','strict-to-untyped-malloc',
    'strict-to-untyped-descriptor','strict-to-untyped-zero-digest',
    'strict-c-free','strict-h-free','strict-c-sized','strict-h-sized',
    'strict-c-aligned-sized','strict-h-aligned-sized','strict-unknown',
    'strict-checked-zero','strict-zero-size','strict-large','strict-zero-digest',
]
for mode in policy_failures:
    run([policy,mode],expected=-signal.SIGABRT,diagnostic='free type mismatch',label='free policy '+mode)
private=OUT/'libirralloc.test.so' if not boolean('RUST_UB_CHECKS',False) else LIB
local_symbols=run(['llvm-nm','--defined-only',private],label='locate private policy page')
policy_symbols=[line.split()[0] for line in local_symbols.splitlines() if line.split() and line.split()[-1]=='irralloc_type_policy_page']
require(len(policy_symbols)==1 and int(policy_symbols[0],16)%4096==0, 'Validation failed: len(policy_symbols)==1 and int(policy_symbols[0],16)%4096==0')
for mode in ['readonly-off','readonly-on']:
    run([policy,mode,policy_symbols[0]],expected=-signal.SIGSEGV,label='free policy '+mode)
fork_policy=compile_fixture(cc,'fork_policy')
for mask in range(4):
    run([fork_policy,mask],label=f'late parent policy {mask} reaches child and grandchild',timeout=30)
for mode in ['readonly','descriptor']:
    run([fork_policy,mode,policy_symbols[0]],label='unselected child policy '+mode+' is read-only')
run([fork_policy,'capabilities',policy_symbols[0]],label='child cannot acquire policy writes or inherit parent writer')
libc_abi=compile_fixture(cc,'libc_abi')
run([libc_abi],label='installed libc signatures, LP64 layouts and OS selectors')
libc_usage=compile_fixture(cc,'libc_usage')
for mode in ('entropy','diagnostic','deferred','deferred-alias','async','async-alias','streams','shared-stream'):
    if mode=='diagnostic' and boolean('WARNINGS_ARE_ERRORS',False):continue
    run([libc_usage,mode],label='libc cancellation and FILE usage '+mode)
for name in ['abi_cpp','dso_lifetime','large_growth','large_concurrent','stats','statistics_stack','valid_sequences']:
    target=compile_fixture(cxx if name=='abi_cpp' else cc,name,cpp=name=='abi_cpp')
    argv=[target]
    if name=='dso_lifetime':argv+=[compile_fixture(cc,'descriptor_dso',shared=True,link=False)]
    run(argv,label=name,timeout=90)
    if name=='abi_cpp':
        run([target,'strict'],label='strict C++ matching typed and ordinary untyped frees')
        for index in range(8):
            run([target,'strict-delete-'+str(index)],expected=-signal.SIGABRT,
                diagnostic='free type mismatch',label='strict C++ type-0 delete '+str(index))
consumer=compile_fixture(cc,'consumer',link=False)
run([consumer],extra_env={'LD_PRELOAD':str(LIB)},label='uninstrumented standard API preload')
legacy=compile_fixture('gcc','legacy_alloc',link=False)
run([legacy],extra_env={'LD_PRELOAD':str(LIB)},label='GCC preload valloc/pvalloc, rounding, overflow and errno')
for compiler in (cc, env['EXTERNAL_GCC']):
    name = pathlib.Path(compiler).name
    typed_object_size = compile_fixture(compiler, 'typed_object_size', extra_flags=('-D_FORTIFY_SOURCE=3',))
    run([typed_object_size], label=f'{name} generic and typed static and dynamic allocation sizes')
    run([typed_object_size, 'generic-overflow'], expected=-signal.SIGABRT,
        diagnostic='buffer overflow detected',
        label=f'{name} fortify rejects oversized generic allocation copy')
    run([typed_object_size, 'overflow'], expected=-signal.SIGABRT, diagnostic='buffer overflow detected',
        label=f'{name} fortify rejects oversized typed allocation copy')
native_policy = json.loads((OUT/'native-policy.json').read_text())
for language, compiler, standard, extra in [
    ('c', cc, 'c17', []),
    ('c++', cxx, 'c++17', cxx_assertion_flags(env)),
]:
    bounds = native_policy.get('bounds_safety_flags', {}).get(language, [])
    if not bounds:
        continue
    fixture = FIX/('bounds-safety-' + language)
    run([compiler, '-std=' + standard, '-O2', '-Wall', '-Wextra',
         '-fsanitize=integer', '-fsanitize-trap=all', *extra, *bounds,
         '-I', ROOT/'include', '-fPIE', '-pie', '-x', language,
         ROOT/'tests/bounds_safety.c', '-x', 'none', LIB, '-Wl,-rpath,' + str(OUT),
         '-o', fixture], label='compile allocation bounds fixture ' + language)
    outcome = run([fixture], label='allocation bounds fixture ' + language).strip()
    if outcome == 'allocation bounds instrumentation unavailable':
        continue
    require(outcome == 'allocation bounds checked', 'Unexpected bounds fixture output: ' + outcome)
    run([fixture, 'overflow'], expected=-signal.SIGILL,
        label='bounds safety traps a one-past allocation write ' + language)
    run([fixture, 'overflow', 'out'], expected=-signal.SIGILL,
        label='bounds safety rejects excess output capacity ' + language)
shim=compile_fixture(cc,'fault_shim',shared=True,link=False)
run([policy,'protect-failure'],expected=-signal.SIGABRT,
    diagnostic='failed to establish required memory protection',
    extra_env={'LD_PRELOAD':str(shim)},label='strict preference protection fails closed')
faults=compile_fixture(cc,'faults')
if int(configuration.get('CONFIG_TYPE_METADATA_REGION_SIZE',34359738368))>=65536:
    run([faults,'metadata-commit'],extra_env={'LD_PRELOAD':str(shim)},
        label='failed metadata commit restores protection and permits retry')
for mode in ['map','map-large','map-eagain','map-large-eagain','commit','commit-partial','fixed-failure','fixed-privileged','fixed-eagain','hole','growth-partial']:run([faults,mode],extra_env={'LD_PRELOAD':str(shim)},label='mapping '+mode+' preservation')
run([faults,'growth-partial-fatal'],expected=-signal.SIGABRT,diagnostic='failed to establish required memory protection',
    extra_env={'LD_PRELOAD':str(shim)},label='failed growth protection rollback fails closed')
for mode in ['hint-enomem','hint-einval','hint-ignored']:
    run([faults,mode],extra_env={'LD_PRELOAD':str(shim)},label='non-fixed high-address '+mode)
realloc_policy=compile_fixture(cc,'realloc_policy')
run([realloc_policy,0,'default'],label='default realloc compatibility and identity preservation',timeout=90)
run([realloc_policy,0,'race'],label='four-mode policy selection race and fork',timeout=90)
cpp_realloc=compile_fixture(cxx,'realloc_cpp',cpp=True)
isolated_working=int(configuration.get('CONFIG_ISOLATED_TYPES_MAX',16))>0 and int(configuration.get('CONFIG_ISOLATED_VA_BUDGET',67108864))>=67108864
for mask in range(4):
    for mode in ['positive','fork']:
        run([realloc_policy,mask,mode],label=f'realloc policy {mask} {mode}',timeout=90)
    run([realloc_policy,mask,'readonly',policy_symbols[0]],expected=-signal.SIGSEGV,label=f'policy {mask} is read-only')
    for mode in ['wrong-small','wrong-same','wrong-large','wrong-remap','wrong-zero-size',
                 'wrong-zero-digest','wrong-huge','wrong-overflow','to-untyped-small',
                 'to-untyped-large','to-untyped-zero-digest','to-untyped-over-aligned']:
        run([realloc_policy,mask,mode],expected=-signal.SIGABRT,diagnostic='realloc type mismatch',label=f'realloc policy {mask} {mode}')
    if isolated_working:
        run([realloc_policy,mask,'wrong-isolated'],expected=-signal.SIGABRT,diagnostic='realloc type mismatch',label=f'realloc policy {mask} wrong-isolated')
    if mask&2:
        for mode in ['strict-ordinary','strict-array','strict-zero-small','strict-unknown-large',
                     'strict-zero-same','strict-zero-remap','strict-zero-zero-size',
                     'strict-zero-zero-digest','strict-zero-overflow']:
            run([realloc_policy,mask,mode],expected=-signal.SIGABRT,diagnostic='realloc type mismatch',label=f'realloc policy {mask} {mode}')
    if mask&1:
        run([realloc_policy,mask,'free-zero'],expected=-signal.SIGABRT,diagnostic='free type mismatch',label=f'realloc policy {mask} strict free independence')
    for mode in ['failure-map','failure-large']:
        run([realloc_policy,mask,mode],extra_env={'LD_PRELOAD':str(shim)},label=f'typed realloc {mask} {mode}',timeout=90)
    run([cpp_realloc,mask],label=f'C++ typed over-aligned realloc policy {mask}')
    run([cpp_realloc,mask,'wrong'],expected=-signal.SIGABRT,diagnostic='realloc type mismatch',label=f'C++ wrong-type realloc policy {mask}')
    if mask&2:
        run([cpp_realloc,mask,'zero'],expected=-signal.SIGABRT,diagnostic='realloc type mismatch',label=f'C++ type-0 realloc policy {mask}')
for mode in ['interior','freed']:
    run([realloc_policy,3,mode],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',label='typed realloc invalid '+mode)
edges=compile_fixture(cc,'api_edges')
run([edges],label='checked output storage and canonical text boundaries')
typed_calloc=compile_fixture(cc,'typed_calloc')
for mask in range(4):
    run([typed_calloc,mask,'positive'],label=f'typed calloc policy {mask}: zeroing, metadata, zero products and overflow')
for mode,diagnostic in [('bad-abi','unsupported type descriptor'),('bad-flags','unsupported type descriptor'),
                        ('bad-alignment','invalid type alignment'),('bad-unknown','invalid unknown type descriptor'),
                        ('conflict','conflicting type descriptor layout'),('wrong-free','free type mismatch'),
                        ('strict-unknown','allocation API version mismatch')]:
    run([typed_calloc,3 if mode=='strict-unknown' else 0,mode],expected=-signal.SIGABRT,
        diagnostic=diagnostic,label='typed calloc '+mode)
ownership=compile_fixture(cc,'ownership_edges')
run([ownership,'foreign-size'],label='reserved table marker is an unknown foreign object')
for mode in ['free','usable','realloc']:
    run([ownership,mode],expected=-signal.SIGABRT,diagnostic='invalid allocation pointer',
        label='deleted-entry marker rejected by '+mode)
for mode in ['version','flags','unknown','alignment','text','free-alignment']:
    run([edges,mode],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',label='invalid descriptor '+mode)
run([faults,'unmap'],expected=-signal.SIGABRT,diagnostic='munmap failure',extra_env={'LD_PRELOAD':str(shim)},label='required unmap failure')
has_quarantine=(int(configuration.get('CONFIG_REGION_QUARANTINE_RANDOM_LENGTH',256))>0 or int(configuration.get('CONFIG_REGION_QUARANTINE_QUEUE_LENGTH',1024))>0)
if has_quarantine and int(configuration.get('CONFIG_REGION_QUARANTINE_SKIP_THRESHOLD',33554432))>400000:
    for mode in ['protect','purge']:
        run([faults,mode],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',extra_env={'LD_PRELOAD':str(shim)},label='required '+mode+' failure')
from dependency_policy import versions
fixture_flags=['--cfg','chacha20_backend="soft"','--cfg','poly1305_backend="soft"',*HOST_RUST_FLAGS]
fixture_env={'RUSTFLAGS':shlex.join(fixture_flags),
             'CARGO_ENCODED_RUSTFLAGS':'\x1f'.join(fixture_flags)}
primitives=OUT/'primitives'
run(['cargo','build','--release','--frozen','--manifest-path',ROOT/'tests/primitives/Cargo.toml',
     '--target-dir',primitives],extra_env=fixture_env,label='compile Rust primitive reference fixtures',timeout=180)
for manifest in (ROOT/'Cargo.toml', ROOT/'tests/primitives/Cargo.toml'):
    metadata=json.loads(run(['cargo','metadata','--offline','--frozen','--format-version','1',
                            '--manifest-path',manifest],label='offline dependency graph '+str(manifest.relative_to(ROOT))))
    members = set(metadata['workspace_members'])
    require({p['name']:p['version'] for p in metadata['packages'] if p['id'] not in members} == versions(), "Validation failed: {p['name']:p['version'] for p in metadata['packages'] if p['id'] not in members} == versions()")
without_soft=[]
flag_iterator=iter(rust_flags)
for flag in flag_iterator:
    if flag=='--cfg':
        value=next(flag_iterator)
        if value!='chacha20_backend="soft"':without_soft.extend((flag,value))
    else:without_soft.append(flag)
run(['cargo','check','--release','--frozen','--target',TARGET,'--target-dir',OUT/'nonsoft-rust'],
    expected=101,diagnostic='irralloc\'s vendored chacha20 requires chacha20_backend=',
    extra_env={'RUSTFLAGS':shlex.join(without_soft),'CARGO_ENCODED_RUSTFLAGS':'\x1f'.join(without_soft)},
    label='ChaCha rejects compilation without mandatory software backend',timeout=180)
run([primitives/'release/canary-cache'], label='cached tags match selected backend across slots and generations')
run([primitives/'release/constant-time-integers'], label='upstream constant-time integer operations match native oracle')
run([primitives/'release/aead-contract'], label='upstream AEAD authentication failure clears in-place and separate output')
arithmetic=primitives/'release/arithmetic'
run([primitives/'release/geometry-lookup'], label='size-class lookup table oracle')
run([primitives/'release/slot-bitmap'], label='circular and uniform-rank slot bitmap scalar oracles')
for mode in ['zero', 'oversized', 'start', 'rank-zero', 'rank-oversized']:
    run([primitives/'release/slot-bitmap', mode], expected=-signal.SIGABRT,
        diagnostic='invalid slab bitmap geometry', label='slot bitmap rejects '+mode)
without_poly=[]
flag_iterator=iter(rust_flags)
for flag in flag_iterator:
    if flag=='--cfg':
        value=next(flag_iterator)
        if value!='poly1305_backend="soft"':without_poly.extend((flag,value))
    else:without_poly.append(flag)
run(['cargo','check','--release','--frozen','--target',TARGET,'--target-dir',OUT/'nonsoft-poly-rust'],
    expected=101,diagnostic='irralloc requires poly1305_backend=',
    extra_env={'RUSTFLAGS':shlex.join(without_poly),'CARGO_ENCODED_RUSTFLAGS':'\x1f'.join(without_poly)},
    label='Poly1305 rejects compilation without mandatory software backend',timeout=180)
lines=run([arithmetic],label='Rust reciprocal division and ChaCha8 paths').splitlines()
for mode in ['zero32','zero64','uninitialized32','uninitialized64']:
    run([arithmetic,mode],expected=-signal.SIGABRT,diagnostic='divisor' if mode.startswith('zero') else 'divider',label='division rejects '+mode)
def chacha8(key,counter,length,stream=0):
    words=list(struct.unpack('<4I',b'expand 32-byte k'))+list(struct.unpack('<8I',key))+[counter&0xffffffff,counter>>32,stream&0xffffffff,stream>>32]
    out=bytearray();mask=0xffffffff
    def rotate(v,n):return ((v<<n)|(v>>(32-n)))&mask
    while len(out)<length:
        x=words.copy()
        def quarter(a,b,c,d):
            x[a]=(x[a]+x[b])&mask;x[d]=rotate(x[d]^x[a],16)
            x[c]=(x[c]+x[d])&mask;x[b]=rotate(x[b]^x[c],12)
            x[a]=(x[a]+x[b])&mask;x[d]=rotate(x[d]^x[a],8)
            x[c]=(x[c]+x[d])&mask;x[b]=rotate(x[b]^x[c],7)
        for _ in range(4):
            for indices in [(0,4,8,12),(1,5,9,13),(2,6,10,14),(3,7,11,15),(0,5,10,15),(1,6,11,12),(2,7,8,13),(3,4,9,14)]:quarter(*indices)
        out+=struct.pack('<16I',*((x[i]+words[i])&mask for i in range(16)))
        words[12]=(words[12]+1)&mask
        if words[12]==0:words[13]=(words[13]+1)&mask
    return out[:length].hex()
require(len(lines)==276 and lines[0]==chacha8(bytes(32),0,128), 'Validation failed: len(lines)==276 and lines[0]==chacha8(bytes(32),0,128)')
for length in range(257):require(lines[length+1]==chacha8(bytes([length&255])+bytes(31),0xffffffff,length), 'Validation failed: lines[length+1]==chacha8(bytes([length&255])+bytes(31),0xffffffff,length)')
position=258
for stream in [1,0x1122334455667788,0xffffffffffffffff]:
    for block in [0,1,0xffffffff,1<<32,0xffffffffffffffff-4,0xffffffffffffffff]:
        require(lines[position]==chacha8(bytes(i*7+3 for i in range(32)),block,128,stream), 'Validation failed: lines[position]==chacha8(bytes(i*7+3 for i in range(32)),block,128,stream)')
        position+=1
records.append(dict(label='independent Python ChaCha8 reference, all tails, nonzero nonces and counter carry',passed=True))
random_test=primitives/'release/random-contract'
derived=run([random_test],label='RNG partitioning, reseed boundaries, derive and wide bounds').splitlines()
seed=bytes((19+i*7)&255 for i in range(40))
parent=bytes.fromhex(chacha8(seed[:32],0,336,int.from_bytes(seed[32:],'little')))
require(len(derived)==3, 'Validation failed: len(derived)==3')
for i in range(2):
    material=parent[i*40:(i+1)*40]
    require(derived[i]==chacha8(material[:32],0,256,int.from_bytes(material[32:],'little')), "Validation failed: derived[i]==chacha8(material[:32],0,256,int.from_bytes(material[32:],'little'))")
require(derived[2]==parent[80:336].hex(), 'Validation failed: derived[2]==parent[80:336].hex()')
records.append(dict(label='independent Python oracle for derived streams and parent advancement',passed=True))
run([random_test,'uninitialized'],expected=-signal.SIGABRT,diagnostic='uninitialized RNG',label='RNG rejects use before initialization')
run([random_test,'uninitialized-word'],expected=-signal.SIGABRT,diagnostic='uninitialized RNG',label='RNG rejects word draw before initialization')
run([sys.executable,ROOT/'rustc_policy.py','rustc','--crate-name','chacha20',
     '--crate-type=lib',*HOST_RUST_FLAGS,'--emit=metadata','--cap-lints','allow',ROOT/'tests/unsafe_policy.rs',
     '-o',FIX/'unsafe-policy.rmeta'],expected=1,diagnostic='usage of an `unsafe` block',
    label='primitive unsafe policy cannot be downgraded by dependency lint caps')
for forced in [['--force-warn=unsafe_code'],['--force-warn','unsafe-code'],
               ['--force-warn=warnings']]:
    run([sys.executable,ROOT/'rustc_policy.py','rustc','--crate-name','chacha20',
         '--crate-type=lib',*HOST_RUST_FLAGS,'--emit=metadata',*forced,
         ROOT/'tests/unsafe_policy.rs','-o',FIX/'forced-unsafe-policy.rmeta'],
        expected=1,diagnostic='usage of an `unsafe` block',
        label='primitive unsafe policy rejects '+' '.join(forced))
exports=run(['nm','-D','--defined-only',LIB],label='inspect exported ABI')
run([sys.executable,ROOT/'rustc_policy.py','rustc','--crate-name','irralloc_siphash',
     '--crate-type=lib',*HOST_RUST_FLAGS,'--emit=metadata','--cap-lints','allow',
     '--force-warn=unsafe_code',ROOT/'tests/unsafe_policy.rs','-o',FIX/'siphash-unsafe-policy.rmeta'],
    expected=1,diagnostic='usage of an `unsafe` block',
    label='borrowed SipHash forbids unsafe code despite lint overrides')
require('irralloc_typed_aligned_alloc' not in exports and 'irralloc_divide' not in exports and 'chacha_' not in exports, "Validation failed: 'irralloc_typed_aligned_alloc' not in exports and 'irralloc_divide' not in exports and 'chacha_' not in exports")
require('irralloc_type_policy_page' not in exports, "Validation failed: 'irralloc_type_policy_page' not in exports")
require('irralloc_typed_free_aligned' not in exports, "Validation failed: 'irralloc_typed_free_aligned' not in exports")
require('irralloc_malloc_info_impl' not in exports, "Validation failed: 'irralloc_malloc_info_impl' not in exports")
export_names={line.split()[-1] for line in exports.splitlines() if line.split()}
require({'__typed_alloc_v1_register_access_assurances', '__typed_alloc_v1_access_assurances'} <= export_names,
        'Compiler assurance registration and query must be exported')
require({'__typed_alloc_v1_aligned_alloc','__typed_alloc_v1_posix_memalign',
        '__typed_alloc_v1_free_sized','__typed_alloc_v1_free_aligned_sized'} <= export_names, "Validation failed: {'__typed_alloc_v1_aligned_alloc','__typed_alloc_v1_posix_memalign',\n        '__typed_alloc_v1_free_sized','__typed_alloc_v1_free_aligned_sized'} <= export_names")
delete_symbols=['_ZdlPv','_ZdaPv','_ZdlPvm','_ZdaPvm',
                '_ZdlPvRKSt9nothrow_t','_ZdaPvRKSt9nothrow_t',
                '_ZdlPvSt11align_val_t','_ZdaPvSt11align_val_t',
                '_ZdlPvmSt11align_val_t','_ZdaPvmSt11align_val_t',
                '_ZdlPvSt11align_val_tRKSt9nothrow_t','_ZdaPvSt11align_val_tRKSt9nothrow_t']
require({'__typed_alloc_v1_'+name for name in delete_symbols} <= export_names, "Validation failed: {'__typed_alloc_v1_'+name for name in delete_symbols} <= export_names")
require('irralloc_fixture_v2_' not in exports, "Validation failed: 'irralloc_fixture_v2_' not in exports")
require({'valloc','pvalloc','irralloc_valloc','irralloc_pvalloc'} <= {line.split()[-1] for line in exports.splitlines() if line.split()}, "Validation failed: {'valloc','pvalloc','irralloc_valloc','irralloc_pvalloc'} <= {line.split()[-1] for line in exports.splitlines() if line.split()}")
require({'__typed_alloc_v1_calloc', '__typed_alloc_v1_malloc', 'irralloc_malloc',
        '__typed_alloc_v1_realloc', '__typed_alloc_v1_reallocarray',
        '__typed_alloc_v1_set_type_checking', '__typed_alloc_v1_type_checking'} <= export_names, "Validation failed: {'__typed_alloc_v1_calloc', '__typed_alloc_v1_malloc', 'irralloc_malloc',\n        '__typed_alloc_v1_realloc', '__typed_alloc_v1_reallocarray',\n        '__typed_alloc_v1_set_type_checking', '__typed_alloc_v1_type_checking'} <= export_names")
require({'irralloc_refcount_inc', 'irralloc_refcount_dec', '__typed_alloc_v1_refcount_inc',
        '__typed_alloc_v1_refcount_dec', '__typed_alloc_v1_set_strict_refcount_type_checking'} <= {line.split()[-1] for line in exports.splitlines() if line.split()}, "Validation failed: {'irralloc_refcount_inc', 'irralloc_refcount_dec', '__typed_alloc_v1_refcount_inc',\n        '__typed_alloc_v1_refcount_dec', '__typed_alloc_v1_set_strict_refcount_type_checking'} <= {line.split()[-1] for line in exports.splitlines() if line.split()}")
require({'__typed_alloc_v1_allow_alias', 'irralloc_set_compiler_managed',
        'irralloc_set_zero_on_retire', 'irralloc_suppress_interior_reference_warning',
        'irralloc_refcount_unsafe_allow', 'irralloc_refcount_unsafe_revoke',
        'irralloc_enable_privileged', 'irralloc_get_privileged_status',
        'irralloc_last_allocation_failure'} <= export_names, "Validation failed: {'__typed_alloc_v1_allow_alias', 'irralloc_set_compiler_managed',\n        'irralloc_set_zero_on_retire', 'irralloc_suppress_interior_reference_warning',\n        'irralloc_refcount_unsafe_allow', 'irralloc_refcount_unsafe_revoke',\n        'irralloc_enable_privileged', 'irralloc_get_privileged_status',\n        'irralloc_last_allocation_failure'} <= export_names")
require(not {'irralloc_failure_reason_get', 'irralloc_failure_reason_set'} & export_names, "Validation failed: not {'irralloc_failure_reason_get', 'irralloc_failure_reason_set'} & export_names")
require(' h_' not in exports and 'hm_' not in exports, "Validation failed: ' h_' not in exports and 'hm_' not in exports")
symbols={line.split()[-1] for line in exports.splitlines() if line.split()}
if not boolean('CXX_ALLOCATOR',True):require('_Znwm' not in symbols and '_Znam' not in symbols, "Validation failed: '_Znwm' not in symbols and '_Znam' not in symbols")
dynamic=run(['readelf','-d',LIB],label='inspect shared-library dependencies and hardening')
require('BIND_NOW' in dynamic and 'NODELETE' not in dynamic and 'NOOPEN' in dynamic, "Validation failed: 'BIND_NOW' in dynamic and 'NODELETE' not in dynamic and 'NOOPEN' in dynamic")
require('libubsan' not in dynamic and 'libclang_rt' not in dynamic, "Validation failed: 'libubsan' not in dynamic and 'libclang_rt' not in dynamic")
run(['cargo','fmt','--package','irralloc','--','--check'],label='owned Rust formatting')
run(['cargo','fmt','--manifest-path',ROOT/'tests/primitives/Cargo.toml','--','--check'],label='Rust primitive fixture formatting')
run(['rustfmt','--edition','2024','--check',ROOT/'tests/lock_errno.rs',ROOT/'tests/memory_bounds.rs',ROOT/'tests/padding_bounds.rs',ROOT/'tests/reference_state.rs'],label='owned Rust regression fixture formatting')
for name in ('memory_bounds','padding_bounds','lock_errno'):
    extras=[]
    if name=='padding_bounds':
        # The fixture reads the expected panic through catch_unwind.
        extras=['-C','panic=unwind']
    if name=='lock_errno':
        object_file=FIX/'lock_errno.o'
        # Rust's host fixture is PIC/PIE even if the distro Clang default is not.
        run([cc,'-std=c17','-O3','-fPIC','-Wall','-Wextra','-Werror','-c',ROOT/'tests/lock_errno.c','-o',object_file],label='compile deterministic futex errno shim')
        extras=['-C','link-arg='+str(object_file)]
    target=FIX/name
    run(['rustc','--edition=2024',*HOST_RUST_FLAGS,*extras,ROOT/'tests'/(name+'.rs'),'-o',target],label='compile '+name+' Rust regression')
    run([target],label=name+' regression')
for mode,diagnostic in [('fixture_send','cannot be sent between threads safely'),
                        ('fixture_sync','cannot be shared between threads safely'),
                        ('fixture_unlock','method `unlock` is private')]:
    run(['rustc','--edition=2024',*HOST_RUST_FLAGS,'--cfg',mode,'--emit=metadata',
         ROOT/'tests/lock_traits.rs','-o',FIX/(mode+'.rmeta')],expected=1,
        diagnostic=diagnostic,label='thread-bound guard rejects '+mode)
run([sys.executable,ROOT/'tests/refcount_check.py','--build-dir',OUT],label='reference lifecycle and protection suite',timeout=180)
run([sys.executable,ROOT/'tests/wrapper_check.py','--build-dir',OUT],label='Rust dynamic allocator wrapper integration',timeout=180)
format_files=sorted([*ROOT.glob('native/*.[ch]'),*ROOT.glob('native/*.cpp'),*ROOT.glob('include/*.h'),
                     *ROOT.glob('tests/*.[ch]'),*ROOT.glob('tests/*.cpp')])
run(['clang-format','--dry-run','--Werror',*format_files],label='owned native code formatting')
run(['cargo','rustc','--release','--frozen','--target',TARGET,'--target-dir',OUT/'rust','--','-D','warnings'],label='Rust compiler warnings',timeout=180)
capabilities['clippy_available']=shutil.which('cargo-clippy') is not None
if capabilities['clippy_available']:
    run(['cargo','clippy','--no-deps','--release','--frozen','--target',TARGET,'--target-dir',OUT/'rust','--','-W','clippy::all','-W','clippy::pedantic','-W','clippy::nursery','-W','clippy::cargo','-W','clippy::restriction','-D','warnings'],label='Rust Clippy every group with documented exceptions and -D warnings',timeout=180)
else:raise SystemExit('Clippy is required for the owned-code warning audit')
run(['cargo','check','--release','--frozen','--target',TARGET,'--target-dir',OUT/'invalid-geometry-rust'],
    expected=101,diagnostic='configured allocator reservations exceed the four-level user address budget',
    extra_env={'CONFIG_N_ARENA':'256','CONFIG_CLASS_REGION_SIZE':'1099511627776'},
    label='reject aggregate geometry beyond four-level user address space',timeout=180)

run(['cargo','check','--release','--frozen','--target',TARGET,'--target-dir',OUT/'invalid-backend-rust'],
    expected=101,diagnostic='CONFIG_CANARY_BACKEND must be siphash/chacha/xor',
    extra_env={'CONFIG_CANARY_BACKEND':'invalid'},label='reject unknown canary backend',timeout=180)
for rate in ('0','1000001'):
    run(['cargo','check','--release','--frozen','--target',TARGET,'--target-dir',OUT/'invalid-trusted-rate-rust'],
        expected=101,diagnostic='trusted canary sample rate must be between 1 and 1000000',
        extra_env={'CONFIG_TRUSTED_CANARY_SAMPLE_RATE':rate},
        label='reject trusted canary sample rate '+rate,timeout=180)

# A test-only entry version uses the existing canonical descriptor format.
version_dir=OUT/'version-rust'
version_flags=[*rust_flags,'--cfg','irralloc_version_fixture']
run(['cargo','build','--release','--frozen','--target',TARGET,'--target-dir',version_dir],
    extra_env={'RUSTFLAGS':shlex.join(version_flags),'CARGO_ENCODED_RUSTFLAGS':'\x1f'.join(version_flags)},
    label='compile version ownership test archive',timeout=180)
run(['cargo','clippy','--no-deps','--release','--frozen','--target',TARGET,'--target-dir',version_dir,
     '--','-W','clippy::all','-W','clippy::pedantic','-W','clippy::nursery',
     '-W','clippy::cargo','-W','clippy::restriction','-D','warnings'],
    extra_env={'RUSTFLAGS':shlex.join(version_flags),'CARGO_ENCODED_RUSTFLAGS':'\x1f'.join(version_flags)},
    label='all five Clippy groups for private version ownership fixture',timeout=180)
version_archive=convert_archive(version_dir/TARGET/'release/libirralloc_rust.a',OUT/'full-lto-version',env)
version_obj=FIX/'version_ownership.o';version_fixture=FIX/'version_ownership'
run([cc,'-std=c17','-O2','-fno-builtin','-Wall','-Wextra','-Werror','-flto=full',NORMALIZE,
     '-fsanitize=cfi,undefined,bounds,integer','-fsanitize-trap=all','-fvisibility=hidden',
     '-I',ROOT/'include','-c',ROOT/'tests/version_ownership.c','-o',version_obj],label='compile version ownership C harness')
run([cxx,'-fuse-ld=lld','-flto=full',NORMALIZE,'-fsanitize=cfi,undefined,bounds,integer','-fsanitize-trap=all',
     version_obj,OUT/'abi.o',OUT/'new.o','-Wl,--whole-archive',version_archive,
     '-Wl,--no-whole-archive','-lpthread','-ldl','-lm','-o',version_fixture],label='link mixed version ownership regression')
for mask in range(4):
    run([version_fixture,mask,'positive'],label=f'version ownership policy {mask} coexistence and preservation',timeout=90)
for mask in (0,3):
    for known in (0,1):
        for mode in ('sized-free','aligned-sized-free'):
            run([version_fixture,mask,mode,2,known],expected=-signal.SIGABRT,
                diagnostic='allocation API version mismatch',label=f'typed sized free rejects version 2 policy {mask} known {known} {mode}')
    for version in (1,2):
        for known in (0,1):
            for mode in ('free','free-large','same','move','zero','large','remap','huge','array','calloc-free','calloc-realloc'):
                run([version_fixture,mask,mode,version,known],expected=-signal.SIGABRT,
                    diagnostic='allocation API version mismatch',label=f'version {version} to {3-version} policy {mask} known {known} {mode}')
for version in (1,2):
    for known in (0,1):
        for mode in ('generic-free','generic-realloc','calloc-generic-free','calloc-generic-realloc'):
            run([version_fixture,0,mode,version,known],expected=-signal.SIGABRT,
                diagnostic='allocation API version mismatch',label=f'generic realloc retains version {version} known {known} {mode}')
        for mode in ('strict-free','strict-realloc'):
            run([version_fixture,3,mode,version,known],expected=-signal.SIGABRT,
                diagnostic='allocation API version mismatch',label=f'strict generic operation version {version} known {known} {mode}')

isolation=compile_fixture(cc,'isolation',extra_flags=[
    f'-DTEST_FREE_SLABS_MIN_REUSE_DELAY={configuration.get("CONFIG_FREE_SLABS_MIN_REUSE_DELAY",16)}'])
types_max=int(configuration.get('CONFIG_ISOLATED_TYPES_MAX',16))
budget=int(configuration.get('CONFIG_ISOLATED_VA_BUDGET',67108864))
if types_max==0:run([isolation,'disabled'],label='isolated pools disabled')
elif budget<12288:run([isolation,'registration-budget'],label='isolated registration budget')
elif budget==12288:run([isolation,'class-budget'],label='isolated class budget without shared fallback')
elif types_max>=4 and budget>=67108864:
    pool_cpp=compile_fixture(cxx,'isolation_cpp',cpp=True)
    run([pool_cpp],label='isolated C++ allocation/delete and strict realloc')
    for mode in [[],['threads'],['exhaustion']]+([['race']] if types_max>=8 else []):run([isolation,*mode],label='isolation '+(' '.join(mode) or 'contracts'),timeout=90)
    if (boolean('EXTENDED_SIZE_CLASSES', True)
            and int(configuration.get('CONFIG_ISOLATED_REGION_SIZE',2097152)) <= 2097152
            and int(configuration.get('CONFIG_GUARD_SLABS_INTERVAL',1)) == 1):
        run([isolation,'quarantine-progress'],label='isolation can reuse storage after quarantine and trim')
    for mode in ['wrong','strict','double']:
        run([isolation,mode],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',label='isolation '+mode)
    for mode in ['map-failure','commit-failure']:
        run([isolation,mode],extra_env={'LD_PRELOAD':str(shim)},label='isolation '+mode)
if int(configuration.get('CONFIG_GUARDED_SAMPLE_RATE',10000))==1 and guarded_slots>=128:
    sampling=compile_fixture(cc,'sampling')
    run([sampling],label='guarded sampling contracts and bounded fallback')
    for mode in ['left','right','uaf']:
        run([sampling,mode],expected=-signal.SIGSEGV,label='sampled '+mode)
    for mode in ['wrong','strict','sized']+(['canary'] if canary else []):
        run([sampling,mode],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',label='sampled '+mode)
    for mode in ['protect','purge']:
        run([sampling,mode],expected=-signal.SIGABRT,diagnostic='fatal allocator error:',extra_env={'LD_PRELOAD':str(shim)},label='sampled '+mode+' failure')

cfi_rust=FIX/'cfi-edges.a';cfi=FIX/'cfi-edges'
run(['rustc','--edition=2024','--crate-type=staticlib','-C','opt-level=3','-C','panic=abort',*rust_flags,
     ROOT/'tests/cfi_edges.rs','-o',cfi_rust],label='compile Rust CFI edge fixture',timeout=180)
cfi_rust=convert_archive(cfi_rust,OUT/'full-lto-cfi',env)
run([cc,'-O2','-flto=full',NORMALIZE,'-fcf-protection=full','-fvisibility=hidden',
     '-fsanitize=cfi,undefined,bounds,integer','-fsanitize-trap=all','-fuse-ld=lld',
     ROOT/'tests/cfi_edges.c',cfi_rust,'-o',cfi],label='link mixed Rust and C CFI edge fixture')
run([cfi],label='CFI correct Rust-to-C and C-to-Rust indirect calls')
for mode in ['native-bad','rust-bad']:
    run([cfi,mode],expected=-signal.SIGILL,label='CFI traps '+mode)
ub_rust=FIX/'ub-edges.a';ub=FIX/'ub-edges'
run(['rustc','--edition=2024','--crate-type=staticlib',*rust_flags,
     ROOT/'tests/ub_edges.rs','-o',ub_rust],label='compile Rust UB edge fixture with rebuilt core',timeout=180)
ub_rust=convert_archive(ub_rust,OUT/'full-lto-ub',env)
run([cc,'-O2','-flto=full',NORMALIZE,'-fcf-protection=full','-fvisibility=hidden',
     '-fsanitize=cfi,undefined,bounds,integer','-fsanitize-trap=all','-fuse-ld=lld',
     ROOT/'tests/ub_edges.c',ub_rust,'-o',ub],label='link mixed Rust and C UB edge fixture')
run([ub],label='Rust UB checks permit valid raw reads and copies')
if boolean('RUST_UB_CHECKS',False):
    for mode in ['misaligned','overlap']:
        run([ub,mode],expected=-signal.SIGABRT,label='Rust UB checks reject '+mode)
core_settings=json.loads((OUT/'core-sysroot.json').read_text())
ub_setting='yes' if boolean('RUST_UB_CHECKS',False) else 'no'
required_ub={name+'='+ub_setting for name in ('ub-checks','strict-init-checks','extra-const-ub-checks')}
for flags in (rust_flags,HOST_RUST_FLAGS,core_settings['flags'],core_settings['host_flags']):
    active={flags[i+1] for i in range(len(flags)-1) if flags[i]=='-Z'}
    require(required_ub <= active, 'Validation failed: required_ub <= active')
    require(any(flags[i]=='-C' and flags[i+1]=='debug-assertions='+ub_setting for i in range(len(flags)-1)), "Validation failed: any(flags[i]=='-C' and flags[i+1]=='debug-assertions='+ub_setting for i in range(len(flags)-1))")
    codegen = {flags[i+1] for i in range(len(flags)-1) if flags[i] == '-C'}
    require({'debuginfo=0', 'split-debuginfo=off', 'strip=debuginfo', 'overflow-checks=yes'} <= codegen, "Validation failed: {'debuginfo=0', 'split-debuginfo=off', 'strip=debuginfo', 'overflow-checks=yes'} <= codegen")
records.append(dict(label='target, rebuilt core and host Rust UB profile flags verified: '+ub_setting,passed=True))
disassembly=run(['llvm-objdump','-d',LIB],label='inspect allocator CET code generation')
for symbol in ['irralloc_malloc', 'malloc', '__typed_alloc_v1_isolate_type', '__typed_alloc_v1_realloc', '__typed_alloc_v1_reallocarray', '__typed_alloc_v1_set_type_checking']:
    offset=disassembly.find('<'+symbol+'>:');require(offset>=0, 'Validation failed: offset>=0')
    require('endbr64' in disassembly[offset:offset+180], symbol)
records.append(dict(label='Rust/native CET entry instructions present',passed=True))
for symbol in ['irralloc_malloc','__typed_alloc_v1_realloc']:
    offset=disassembly.find('<'+symbol+'>:')
    end=disassembly.find('\n\n',offset)
    require('%fs:0x28' in disassembly[offset:end], symbol)
require('__stack_chk_fail' in run(['readelf','-rW',LIB],label='inspect stack guard and FFI relocations'), "Validation failed: '__stack_chk_fail' in run(['readelf','-rW',LIB],label='inspect stack guard and FFI relocations')")
sections=run(['readelf','-SW',LIB],label='inspect ELF debug sections')
require('.debug_' not in sections, "Validation failed: '.debug_' not in sections")
segments=run(['llvm-readelf','-lW',LIB],label='inspect stack permissions and RELRO')
stack=next(line for line in segments.splitlines() if 'GNU_STACK' in line)
require('E' not in stack.split()[6] and 'GNU_RELRO' in segments, "Validation failed: 'E' not in stack.split()[6] and 'GNU_RELRO' in segments")
require('(RELR)' in dynamic, "Validation failed: '(RELR)' in dynamic")
if boolean('RUST_UB_CHECKS',False):
    require('.symtab' in sections, "Validation failed: '.symtab' in sections")
else:
    require('.symtab' not in sections, "Validation failed: '.symtab' not in sections")
    companion=run(['llvm-readelf','-SW',private],label='test companion retains private symbols')
    require('.symtab' in companion, "Validation failed: '.symtab' in companion")
    # Stripping may change ELF section-directory fields, never loaded code/data.
    section_flags = ['llvm-readelf', '--elf-output-style=JSON', '--sections']
    public_listing = run([*section_flags, LIB],label='read production ELF section metadata')
    private_listing = run([*section_flags, private],label='read companion ELF section metadata')
    require(allocated_sections(LIB, public_listing) == allocated_sections(private, private_listing),
            'Allocated production and companion ELF sections differ')
records.append(dict(label='nonexecutable stack, RELRO, packed relocations and profile-specific symbol stripping verified',passed=True))
records.append(dict(label='Rust stack guards and absent debug information verified',passed=True))
records.append(dict(label='ABI visibility and trap-runtime dependency assertions',passed=True))
save_report()
print(f'{sum(record["passed"] for record in records)} checks passed; {REPORT}')
