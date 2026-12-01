#define _GNU_SOURCE
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
static pthread_barrier_t ready;
static size_t iterations;
static int moving;
static void resize(unsigned char **p, size_t i) {
  unsigned char *old = *p;
  size_t n = moving ? (i % 2 ? 500 : 700) : (i % 2 ? 500 : 501);
  *p = irralloc_realloc(old, n);
  assert(*p && (*p)[0] == 0x43 && (*p)[499] == 0x43);
  assert(moving ? *p != old : *p == old);
}
static void *worker(void *unused) {
  (void)unused;
  unsigned char *p = irralloc_malloc(500);
  assert(p);
  memset(p, 0x43, 500);
  for (size_t i = 0; i < 2000; i++)
    resize(&p, i);
  int result = pthread_barrier_wait(&ready);
  assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
  result = pthread_barrier_wait(&ready);
  assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
  for (size_t i = 0; i < iterations; i++)
    resize(&p, i);
  irralloc_free(p);
  return NULL;
}
int main(int argc, char **argv) {
  assert(argc == 4);
  moving = strcmp(argv[1], "moving") == 0;
  assert(moving || strcmp(argv[1], "same-class") == 0);
  unsigned threads = (unsigned)fixture_number(argv[2], 10, 64);
  assert(threads > 0);
  iterations = (size_t)fixture_number(argv[3], 10, SIZE_MAX / threads);
  assert(iterations > 0);
  pthread_t workers[64];
  assert(pthread_barrier_init(&ready, NULL, threads + 1) == 0);
  for (unsigned i = 0; i < threads; i++)
    assert(pthread_create(&workers[i], NULL, worker, NULL) == 0);
  struct timespec start, end;
  int result = pthread_barrier_wait(&ready);
  assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
  assert(clock_gettime(CLOCK_MONOTONIC, &start) == 0);
  result = pthread_barrier_wait(&ready);
  assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
  for (unsigned i = 0; i < threads; i++)
    assert(pthread_join(workers[i], NULL) == 0);
  assert(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
  assert(pthread_barrier_destroy(&ready) == 0);
  double seconds = (double)(end.tv_sec - start.tv_sec) +
                   (double)(end.tv_nsec - start.tv_nsec) / 1000000000.0;
  printf(
      "{\"mode\":\"%s\",\"threads\":%u,\"operations\":%zu,\"seconds\":%.9f}\n",
      argv[1], threads, iterations * threads, seconds);
  return 0;
}
