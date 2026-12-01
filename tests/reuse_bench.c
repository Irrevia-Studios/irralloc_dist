#define _GNU_SOURCE
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

struct workload {
  size_t size, batch, operations;
  unsigned mode;
  struct typed_alloc_descriptor_v1 descriptor;
};

static pthread_barrier_t gate;

static void rendezvous(void) {
  int result = pthread_barrier_wait(&gate);
  assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
}

static void exercise(const struct workload *work, size_t operations) {
  void *held[64];
  for (size_t round = 0; round < operations / work->batch; ++round) {
    for (size_t i = 0; i < work->batch; ++i) {
      held[i] = work->mode == 0
                    ? malloc(work->size)
                    : __typed_alloc_v1_malloc(&work->descriptor, work->size);
      assert(held[i]);
      if (work->size != 0) {
        volatile unsigned char *payload = held[i];
        payload[0] = 0x37;
        payload[work->size - 1] = 0x73;
      }
    }
    for (size_t i = 0; i < work->batch; ++i) {
      if (work->mode == 0)
        free(held[i]);
      else
        __typed_alloc_v1_free(&work->descriptor, held[i]);
    }
  }
}

static void *worker(void *argument) {
  const struct workload *work = argument;
  exercise(work, 16384);
  rendezvous(); /* All workers finish warmup before the clock starts. */
  rendezvous(); /* The timed start gate. */
  exercise(work, work->operations);
  rendezvous(); /* The timed completion gate. */
  rendezvous(); /* Keep thread teardown outside timing. */
  return NULL;
}

int main(int argc, char **argv) {
  assert(argc == 6);
  assert(irralloc_set_compiler_managed(0) == 0);
  struct workload work = {.mode = (unsigned)fixture_number(argv[1], 10, 2),
                          .size = (size_t)fixture_number(argv[2], 10, SIZE_MAX),
                          .batch = (size_t)fixture_number(argv[4], 10, 64),
                          .operations =
                              (size_t)fixture_number(argv[5], 10, SIZE_MAX),
                          .descriptor = {.abi_version = TYPED_ALLOC_ABI_VERSION,
                                         .flags = TYPED_ALLOC_KNOWN,
                                         .object_alignment = 16}};
  unsigned threads = (unsigned)fixture_number(argv[3], 10, 16);
  assert(threads > 0 && work.batch > 0 && work.operations > 0);
  assert(work.operations % work.batch == 0 && 16384 % work.batch == 0);
  assert(work.operations <= SIZE_MAX / threads);
  work.descriptor.object_size = work.size;
  work.descriptor.identity[0] = 0x6d;
  for (size_t i = 0; i < 8; ++i)
    work.descriptor.identity[24 + i] = (unsigned char)(work.size >> (i * 8));
  if (work.mode == 2)
    assert(__typed_alloc_v1_register_access_assurances(
               &work.descriptor, TYPED_ALLOC_ACCESS_ALL) == 0);

  Dl_info provider, current;
  assert(dladdr((void *)malloc, &provider) && provider.dli_fname);
  void *entries[] = {(void *)free, (void *)__typed_alloc_v1_malloc,
                     (void *)__typed_alloc_v1_free};
  for (size_t i = 0; i < sizeof(entries) / sizeof(entries[0]); ++i)
    assert(dladdr(entries[i], &current) &&
           current.dli_fbase == provider.dli_fbase);

  pthread_t workers[16];
  assert(pthread_barrier_init(&gate, NULL, threads + 1) == 0);
  for (unsigned i = 0; i < threads; ++i)
    assert(pthread_create(&workers[i], NULL, worker, &work) == 0);
  rendezvous();
  struct timespec start, end;
  assert(clock_gettime(CLOCK_MONOTONIC, &start) == 0);
  rendezvous();
  rendezvous();
  assert(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
  rendezvous();
  for (unsigned i = 0; i < threads; ++i)
    assert(pthread_join(workers[i], NULL) == 0);
  assert(pthread_barrier_destroy(&gate) == 0);
  double seconds = (double)(end.tv_sec - start.tv_sec) +
                   (double)(end.tv_nsec - start.tv_nsec) / 1e9;
  assert(seconds > 0);
  printf("{\"mode\":%u,\"size\":%zu,\"threads\":%u,\"batch\":%zu,"
         "\"operations\":%zu,\"seconds\":%.9f,\"provider\":\"%s\"}\n",
         work.mode, work.size, threads, work.batch, work.operations * threads,
         seconds, provider.dli_fname);
  return 0;
}
