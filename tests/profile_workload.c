/* Isolated compiler-counter workloads, also runnable without instrumentation.
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

int main(int argc, char **argv) {
  assert(argc == 5);
  const int private_domain = strcmp(argv[1], "private") == 0;
  const int typed = private_domain || strcmp(argv[1], "typed") == 0;
  assert(typed || strcmp(argv[1], "generic") == 0);
  const size_t size = (size_t)fixture_number(argv[2], 10, SIZE_MAX);
  const size_t rounds = (size_t)fixture_number(argv[3], 10, SIZE_MAX);
  const size_t width = (size_t)fixture_number(argv[4], 10, 256);
  assert(size > 0 && rounds > 0 && width > 0);
  struct typed_alloc_descriptor_v1 descriptor = {0};
  descriptor.abi_version = 1;
  descriptor.flags = TYPED_ALLOC_KNOWN;
  descriptor.identity[0] = 0x73;
  descriptor.canonical_type = "profile-workload";
  if (private_domain)
    assert(__typed_alloc_v1_isolate_type(&descriptor) == 0);
  Dl_info provider = {0};
  /* Identify the loaded shared object that supplies malloc. */
  assert(dladdr((const void *)malloc, &provider) != 0);
  assert(strstr(provider.dli_fname, "libirralloc.so") != NULL);
  void *held[256] = {0};
  struct timespec start = {0}, end = {0};
  assert(clock_gettime(CLOCK_MONOTONIC, &start) == 0);
  for (size_t round = 0; round < rounds; ++round) {
    for (size_t i = 0; i < width; ++i) {
      held[i] =
          typed ? __typed_alloc_v1_malloc(&descriptor, size) : malloc(size);
      assert(held[i] != NULL);
      memset(held[i], 0x65, size);
    }
    for (size_t i = 0; i < width; ++i)
      free(held[i]); /* Generic free must retain stored typed ownership. */
  }
  assert(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
  const double seconds = (double)(end.tv_sec - start.tv_sec) +
                         (double)(end.tv_nsec - start.tv_nsec) / 1000000000.0;
  printf("{\"mode\":\"%s\",\"size\":%zu,\"rounds\":%zu,\"width\":%zu,"
         "\"seconds\":%.9f,\"provider\":\"%s\"}\n",
         argv[1], size, rounds, width, seconds, provider.dli_fname);
  return 0;
}
