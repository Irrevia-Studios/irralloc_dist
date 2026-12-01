#!/usr/bin/env python3
"""Check allocator ABI assumptions against one local Linux source release."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain import command_tools, configure_tools
from validation import require


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--kernel-source', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    source = Path(args.kernel_source).resolve()
    makefile = (source / 'Makefile').read_text()
    version = [int(re.search(r'^' + name + r'\s*=\s*(\d+)\s*$', makefile,
                             re.MULTILINE).group(1))
               for name in ('VERSION', 'PATCHLEVEL', 'SUBLEVEL')]
    require(not re.search(r'^EXTRAVERSION[ \t]*=[ \t]*\S', makefile, re.MULTILINE),
            'Select a stable release source tree')
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=False)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith('CONFIG_') and k != 'LD_PRELOAD'}
    configure_tools(env, out / 'toolchain.json')
    inputs = ['Makefile', 'arch/x86/entry/syscalls/syscall_64.tbl', 'mm/memfd.c',
              'mm/mprotect.c', 'mm/madvise.c', 'lib/vdso/gettimeofday.c',
              'Documentation/ABI/stable/vdso']
    record = dict(complete=False, version='.'.join(map(str, version)),
                  kernel_source=str(source), kernel_inputs={n: digest(source / n) for n in inputs},
                  allocator_inputs={n: digest(ROOT / n) for n in
                                    ('src/os.rs', 'src/futex.rs', 'src/runtime.rs',
                                     'tests/kernel_api.c', 'tests/kernel_api_check.py',
                                     'tests/libc_abi.c')}, checks=[])

    def save():
        (out / 'results.json').write_text(json.dumps(record, indent=2) + '\n')

    def run(command):
        command = command_tools(command, env)
        result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True,
                                text=True, timeout=180)
        record['checks'].append(dict(command=command, returncode=result.returncode,
                                     stdout=result.stdout, stderr=result.stderr))
        save()
        require(result.returncode == 0, result.stdout + result.stderr)

    headers = out / 'headers'
    run(['make', '-C', source, 'O=' + str(headers), 'ARCH=x86',
         'HOSTCC=' + env['CC'], '-j2', 'headers'])
    include = headers / 'usr/include'
    record['exported_headers_sha256'] = {str(p.relative_to(include)): digest(p)
                                         for p in sorted(include.rglob('*.h'))}
    code = (version[0] << 16) + (version[1] << 8) + min(version[2], 255)
    run([env['CC'], '-std=c17', '-O2', '-Wall', '-Wextra', '-Werror',
         '-isystem', include, '-DTEST_KERNEL_VERSION=' + str(code),
         ROOT / 'tests/kernel_api.c', '-o', out / 'kernel-api'])
    run([out / 'kernel-api'])
    run([env['CC'], '-std=c17', '-O2', '-Wall', '-Wextra', '-Werror',
         '-isystem', include, '-I', ROOT / 'include',
         ROOT / 'tests/libc_abi.c', '-o', out / 'libc-api'])
    run([out / 'libc-api'])
    record['complete'] = True
    save()
    print('Kernel ' + record['version'] + ' x86-64 UAPI and host libc ABI checks passed')


if __name__ == '__main__':
    main()
