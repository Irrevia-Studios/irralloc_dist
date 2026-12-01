#!/usr/bin/env python3
"""Check an installed package with small consumers, ELF inspection and notices."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from validation import require
from hardening import cxx_assertion_flags
from process_policy import decoded_output

C_SOURCE = r'''#define _GNU_SOURCE
#include <irralloc.h>
#include <assert.h>
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
  Dl_info provider = {0};
  const struct typed_alloc_descriptor_v1 descriptor = {
      .abi_version = TYPED_ALLOC_ABI_VERSION,
      .flags = TYPED_ALLOC_KNOWN,
      .identity = {0x71},
      .object_size = 64,
      .object_alignment = 8,
      .canonical_type = "package-smoke"};
  const unsigned char zero[64] = {0};
  unsigned char expected[64];
  struct typed_alloc_descriptor_v1 actual = {0};
  void *p;
  void *resized;
  assert(dladdr(dlsym(RTLD_DEFAULT, "malloc"), &provider) != 0);
  assert(provider.dli_fname != NULL);
  printf("malloc provider: %s\n", provider.dli_fname);
  memset(expected, 91, sizeof(expected));
  p = __typed_alloc_v1_calloc(&descriptor, 1, sizeof(expected));
  assert(p != NULL && memcmp(p, zero, sizeof(zero)) == 0);
  memcpy(p, expected, sizeof(expected));
  resized = realloc(p, 600);
  assert(resized != NULL);
  p = resized;
  assert(memcmp(p, expected, sizeof(expected)) == 0);
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(actual.flags == descriptor.flags);
  assert(memcmp(actual.identity, descriptor.identity, sizeof(actual.identity)) == 0);
  free(p);
  puts("typed allocation, generic realloc and generic free passed");
}
'''

CPP_SOURCE = r'''#include <irralloc.h>
#include <cassert>
#include <memory>
#include <vector>

int main() {
  auto value = std::make_unique<unsigned>(73);
  assert(*value == 73);
  std::vector<unsigned> values(259, 17);
  values.resize(1025, 29);
  assert(values.front() == 17 && values.back() == 29);
}
'''


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--library', required=True)
    parser.add_argument('--licensedir', required=True)
    parser.add_argument('--root', default='/', help='Package staging root, if not installed at /')
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    library = Path(args.library).resolve()
    licenses = Path(args.licensedir).resolve()
    stage = Path(args.root).resolve()
    output = Path(args.output).resolve()
    output.mkdir(parents=True, exist_ok=True)
    report = dict(complete=False, scope='Installed-package smoke checks; no native matrix',
                  commands=[], library=str(library))

    def save():
        (output / 'summary.json').write_text(json.dumps(report, indent=2) + '\n')

    save()
    started = time.perf_counter()
    report.update(binary_sha256=digest(library), checker_sha256=digest(Path(__file__)))
    env = os.environ.copy()
    env.pop('LD_PRELOAD', None)
    env['PKG_CONFIG_LIBDIR'] = str(library.parent / 'pkgconfig')
    env['PKG_CONFIG_SYSROOT_DIR'] = str(stage)
    env.pop('PKG_CONFIG_PATH', None)

    def run(command, preload=False):
        selected = {**env, 'LD_PRELOAD': str(library)} if preload else env
        if preload and stage != Path('/'):
            selected['LD_LIBRARY_PATH'] = str(library.parent)
        command_started = time.perf_counter()
        command = [str(part) for part in command]
        try:
            result = subprocess.run(command, env=selected,
                                    text=True, capture_output=True, timeout=30, check=False)
        except subprocess.TimeoutExpired as error:
            report['commands'].append(dict(command=command, preload=str(library) if preload else None,
                returncode=None, timed_out=True, timeout_seconds=30,
                library_search_path=selected.get('LD_LIBRARY_PATH'),
                seconds=time.perf_counter() - command_started,
                stdout=decoded_output(error.stdout), stderr=decoded_output(error.stderr)))
            report['seconds'] = time.perf_counter() - started
            save()
            raise SystemExit('Package smoke command timed out after 30 seconds: ' + str(command)) from error
        report['commands'].append(dict(command=[str(part) for part in command],
            preload=str(library) if preload else None, returncode=result.returncode,
            library_search_path=selected.get('LD_LIBRARY_PATH'),
            seconds=time.perf_counter() - command_started,
            stdout=result.stdout, stderr=result.stderr))
        save()
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr or 'Command failed: ' + str(command))
        return result.stdout

    inventory = json.loads((licenses / 'installed-notices.json').read_text())
    for item in inventory['files']:
        require(digest(licenses / item['path']) == item['sha256'], item['path'])
    report['notice_files'] = len(inventory['files'])
    report['components'] = len(inventory['components'])
    report['system_license_provider'] = inventory['system_license_provider']
    header = stage / 'usr/include/irralloc.h'
    require(header.read_bytes() == (ROOT / 'include/irralloc.h').read_bytes(), "Validation failed: header.read_bytes() == (ROOT / 'include/irralloc.h').read_bytes()")
    report['header_sha256'] = digest(header)
    expected_libdir = '/' + str(library.parent.relative_to(stage))
    require(run(['pkgconf', '--variable=libdir', 'irralloc']).strip() in (
        expected_libdir, str(library.parent)), "Validation failed: run(['pkgconf', '--variable=libdir', 'irralloc']).strip() in (\n        expected_libdir, str(library.parent))")
    cflags = shlex.split(run(['pkgconf', '--cflags', 'irralloc']))
    libs = shlex.split(run(['pkgconf', '--libs', 'irralloc']))
    flags = ['-O2', '-fPIE', '-pie', '-Weverything', '-Werror',
             '-Wno-reserved-identifier', '-Wno-pre-c11-compat',
             '-Wno-c++98-compat', '-Wno-c++98-compat-pedantic']
    for name, source, compiler, standard in [
            ('typed', C_SOURCE, env.get('CC', 'clang'), 'c23'),
            ('cxx', CPP_SOURCE, env.get('CXX', 'clang++'), 'c++17')]:
        path = output / (name + ('.c' if name == 'typed' else '.cpp'))
        path.write_text(source)
        extra = cxx_assertion_flags(env) if name == 'cxx' else []
        run([compiler, '-std=' + standard, *flags, *extra, *cflags, path,
             *libs, '-ldl', '-o', output / name])
        observed = run([output / name], preload=True)
        if name == 'typed':
            require('malloc provider: ' + str(library) + '\n' in observed, "Validation failed: 'malloc provider: ' + str(library) + '\\n' in observed")
        require('PIE' in run(['readelf', '-Wd', output / name]), "Validation failed: 'PIE' in run(['readelf', '-Wd', output / name])")
    run(['gcc', '-O2', '-Wall', '-Wextra', '-Werror', '-fPIE', '-pie',
         ROOT / 'tests/consumer.c', '-o', output / 'legacy'])
    run([output / 'legacy'], preload=True)
    run(['/bin/true'], preload=True)
    dynamic = run(['readelf', '-Wd', library])
    segments = run(['readelf', '-Wl', library])
    notes = run(['readelf', '-Wn', library])
    require(all(value in dynamic for value in ('NOW', 'NOOPEN', '(RELR)')), "Validation failed: all(value in dynamic for value in ('NOW', 'NOOPEN', '(RELR)'))")
    require('GNU_RELRO' in segments, "Validation failed: 'GNU_RELRO' in segments")
    stack = next(line for line in segments.splitlines() if 'GNU_STACK' in line)
    require('RWE' not in stack and 'RW ' in stack, "Validation failed: 'RWE' not in stack and 'RW ' in stack")
    # Startup objects participate in property-note merging; do not infer the
    # whole ELF's IBT eligibility from the allocator compiler flags.
    require('SHSTK' in notes, "Validation failed: 'SHSTK' in notes")
    prologue = run([env.get('OBJDUMP', 'llvm-objdump'), '-d', '--disassemble-symbols=malloc', library])
    require(re.search(r'<malloc[^>]*>:\n[^\n]*\bendbr64\b', prologue), "Validation failed: re.search(r'<malloc[^>]*>:\\n[^\\n]*\\bendbr64\\b', prologue)")
    report['cet_observations'] = dict(ibt_note='IBT' in notes, shstk_note=True,
        malloc_endbr64=True, limits='Instrumentation observations, not hardware enforcement')
    report['checks'] = ['notice hashes', 'installed header', 'pkg-config paths and link',
        'malloc provider', 'typed calloc', 'generic realloc preserves data and type',
        'generic free of typed storage', 'C++ new/delete and vector', 'GCC C consumer',
        'startup preload', 'PIE consumers', 'RELRO/NOW/NOOPEN/RELR',
        'non-executable stack', 'SHSTK note and malloc ENDBR64']
    report['consumer_sha256'] = {name: digest(output / name) for name in ['typed', 'cxx', 'legacy']}
    report['source_sha256'] = {name: digest(output / name) for name in ['typed.c', 'cxx.cpp']}
    report['complete'] = True
    report['seconds'] = time.perf_counter() - started
    save()
    print('Package smoke checks passed in ' + format(report['seconds'], '.3f')
          + ' seconds: ' + str(output / 'summary.json'))


if __name__ == '__main__':
    main()
