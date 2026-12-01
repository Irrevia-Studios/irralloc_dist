#!/usr/bin/env python3
"""Execute cast/bounds checks and prove Polly transformation before timing it."""
import argparse
import json
import os
from pathlib import Path
import signal
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from process_policy import limit_core_dumps
from validation import require
from toolchain import configure_tools, command_tools
from hardening import LINK_FLAGS, polly_flags, cxx_assertion_flags
from full_lto import prepare_link, check_link_freshness


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', default=str(ROOT / 'builds/optimization-probes'))
    args = parser.parse_args()
    out = Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    limit_core_dumps()
    env = os.environ.copy()
    configure_tools(env, out / 'toolchain.json')
    checks = []

    def run(command, label, expected=0):
        command = command_tools(command, env)
        start = time.monotonic()
        result = subprocess.run(command, env=env, text=True, capture_output=True, timeout=120)
        checks.append(dict(label=label, command=command, passed=result.returncode == expected,
                           returncode=result.returncode, expected=expected,
                           stdout=result.stdout, stderr=result.stderr, seconds=time.monotonic() - start))
        (out / 'optimization-results.json').write_text(json.dumps(dict(checks=checks), indent=2) + '\n')
        if result.returncode != expected:
            raise SystemExit(label + ': ' + result.stdout + result.stderr)
        return result.stdout

    cast = out / 'cast.cpp'
    cast.write_text('''struct Base { virtual int value() { return 1; } virtual ~Base() = default; };
struct Derived : Base {};
int main(int argc, char **) {
  Base base; Derived derived; Base *p = argc == 1 ? &derived : &base;
  return static_cast<Derived *>(p)->value() != 1;
}
''')
    for strict in (False, True):
        binary = out / ('cast-strict' if strict else 'cast-default')
        sanitizers = 'cfi' + (',cfi-cast-strict' if strict else '')
        run([env['CXX'], '-O3', '-flto=full', '-fvisibility=hidden',
             *cxx_assertion_flags(env),
             '-fsanitize=' + sanitizers, '-fsanitize-trap=all', cast, '-o', binary], 'compile cast ' + str(strict))
        run([binary], 'valid inherited class cast ' + str(strict))
        run([binary, 'bad'], 'base object downcast ' + str(strict), -signal.SIGILL if strict else 0)

    flex = out / 'flex.c'
    flex.write_text('''#include <stdlib.h>
struct Fixed { int values[1]; };
struct Flexible { int count; int values[]; };
int main(int argc, char **argv) {
  (void)argv;
  if (argc == 1) {
    struct Flexible *p = malloc(sizeof(*p) + 4 * sizeof(int));
    if (!p) return 1;
    p->values[3] = 7; int result = p->values[3] != 7; free(p); return result;
  }
  struct Fixed *p = malloc(sizeof(*p) + 4 * sizeof(int));
  if (!p) return 1;
  p->values[argc] = 7; int result = p->values[argc] != 7; free(p); return result;
}
''')
    bounds = out / 'flex'
    run([env['CC'], '-O3', '-fstrict-flex-arrays=3', '-fsanitize=bounds',
         '-fsanitize-trap=all', flex, '-o', bounds], 'compile strict flexible array bounds')
    run([bounds], 'true flexible array remains usable')
    run([bounds, 'bad'], 'one-element tail has fixed bounds', -signal.SIGILL)

    loop = out / 'loop.c'
    loop.write_text('''#include <stdint.h>
#include <stdio.h>
#include <time.h>
__attribute__((noinline)) void transform(uint32_t *restrict a, const uint32_t *restrict b) {
  for (int i = 0; i < 128; ++i)
    for (int j = 0; j < 128; ++j) a[128*i+j] += b[128*j+i];
}
static uint32_t a[128*128], b[128*128];
int main(void) {
  for (int i = 0; i < 128*128; ++i) b[i] = (uint32_t)i;
  clock_t start = clock();
  for (int n = 0; n < 2000; ++n) transform(a, b);
  for (int i = 0; i < 128; ++i)
    for (int j = 0; j < 128; ++j)
      if (a[128*i+j] != (uint32_t)(2000*(128*j+i))) return 1;
  printf("%.9f\\n", (double)(clock()-start)/CLOCKS_PER_SEC);
  return 0;
}
''')
    native_ir = out / 'native.ll'
    run([env['CC'], '-O3', *polly_flags(env), '-S', '-emit-llvm', loop, '-o', native_ir], 'native Polly transform')
    require('polly.' in native_ir.read_text(), 'No native Polly transformation')
    binaries = {}
    for enabled in (False, True):
        binary = out / ('loop-polly' if enabled else 'loop-baseline')
        link = prepare_link(binary)
        run([env['CC'], '-O3', '-flto=full', *polly_flags({**env, 'CONFIG_POLLY': str(enabled).lower()}, link=True),
             '-Wl,--save-temps', *LINK_FLAGS[1:], loop, '-o', binary], 'combined LTO loop ' + str(enabled))
        if enabled:
            check_link_freshness(binary, link)
            dis = Path(env['AR']).resolve().with_name('llvm-dis')
            run([dis, str(binary) + '.0.4.opt.bc', '-o', out / 'lto.ll'], 'inspect combined LTO transform')
            require('polly.' in (out / 'lto.ll').read_text(), 'No combined LTO Polly transformation')
        binaries[enabled] = binary
    measurements = {False: [], True: []}
    for trial in range(7):
        for enabled in ([False, True] if trial % 2 == 0 else [True, False]):
            measurements[enabled].append(float(run([binaries[enabled]], 'loop oracle and timing ' + str(enabled))))
    summary = dict(native_transformed=True, combined_lto_transformed=True,
                   measurements=measurements,
                   median_ratio=statistics.median(measurements[True]) / statistics.median(measurements[False]),
                   limit='128x128 uint32 transpose-add loop, 2000 repetitions, seven interleaved trials on a shared CPU; no allocator speedup implied')
    (out / 'optimization-results.json').write_text(json.dumps(dict(checks=checks, polly=summary), indent=2) + '\n')
    print('Cast/bounds probes and native/combined-LTO Polly oracles pass; loop median ratio', summary['median_ratio'])


if __name__ == '__main__':
    main()
