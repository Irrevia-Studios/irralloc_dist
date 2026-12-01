#define _GNU_SOURCE
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>

int main(int argc, char **argv) {
  assert(argc == 3);
  unsigned privileged = (unsigned)fixture_number(argv[1], 10, 1);
  size_t iterations = (size_t)fixture_number(argv[2], 10, SIZE_MAX);
  assert(iterations > 0 && irralloc_set_compiler_managed(0) == 0);
  if (privileged)
    assert(irralloc_enable_privileged(1) == 0);
  struct irralloc_privileged_status value;
  for (unsigned i = 0; i < 4096; ++i)
    assert(irralloc_get_privileged_status(&value) == 0);
  Dl_info provider;
  assert(dladdr((void *)irralloc_get_privileged_status, &provider) &&
         provider.dli_fname);
  errno = EDOM;
  struct timespec start, end;
  assert(clock_gettime(CLOCK_MONOTONIC, &start) == 0);
  for (size_t i = 0; i < iterations; ++i)
    assert(irralloc_get_privileged_status(&value) == 0);
  assert(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
  assert(errno == EDOM && value.enabled == privileged);
  double seconds = (double)(end.tv_sec - start.tv_sec) +
                   (double)(end.tv_nsec - start.tv_nsec) / 1e9;
  assert(seconds > 0);
  printf("{\"privileged\":%u,\"iterations\":%zu,\"seconds\":%.9f,"
         "\"provider\":\"%s\"}\n",
         privileged, iterations, seconds, provider.dli_fname);
  return 0;
}
