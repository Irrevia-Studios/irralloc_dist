/* Independent domain-isolation, policy, resource and concurrency contracts. */
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#ifndef TEST_FREE_SLABS_MIN_REUSE_DELAY
#define TEST_FREE_SLABS_MIN_REUSE_DELAY 16
#endif
static struct typed_alloc_descriptor_v1 tag(unsigned id) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = 1,
                                        .object_size = 8,
                                        .object_alignment = 8,
                                        .canonical_type = "domain-fixture"};
  d.identity[0] = 0xd7;
  d.identity[31] = (unsigned char)id;
  return d;
}
static void describe(void *p, const struct typed_alloc_descriptor_v1 *d) {
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(actual.flags == d->flags &&
         memcmp(actual.identity, d->identity, 32) == 0);
}
static void positive(void) {
  struct typed_alloc_descriptor_v1 a = tag(1), b = tag(2),
                                   unknown = {.abi_version = 1};
  assert(__typed_alloc_v1_isolate_type(&unknown) == -1 && errno == EINVAL);
  assert(__typed_alloc_v1_isolate_type(NULL) == -1 && errno == EINVAL);
  errno = EDOM;
  assert(__typed_alloc_v1_isolate_type(&a) == 0 && errno == EDOM);
  assert(__typed_alloc_v1_isolate_type(&a) == 0);
  assert(__typed_alloc_v1_isolate_type(&b) == 0);
  enum { population = 300 };
  void *left[population], *right[population], *shared[population];
  for (size_t i = 0; i < population; i++) {
    left[i] = __typed_alloc_v1_malloc(&a, 16);
    right[i] = __typed_alloc_v1_malloc(&b, 16);
    shared[i] = malloc(16);
    assert(left[i] && right[i] && shared[i]);
  }
  for (size_t i = 0; i < population; i++) {
    for (size_t j = 0; j < population; j++) {
      assert(((uintptr_t)left[i] >> 12) != ((uintptr_t)right[j] >> 12));
      assert(((uintptr_t)shared[i] >> 12) != ((uintptr_t)left[j] >> 12));
      assert(((uintptr_t)shared[i] >> 12) != ((uintptr_t)right[j] >> 12));
    }
  }
  for (size_t i = 0; i < population; i++) {
    free(left[i]);
    free(right[i]);
    free(shared[i]);
  }
  unsigned char *p = __typed_alloc_v1_malloc(&a, 16);
  assert(p);
  memset(p, 0x43, 16);
  const size_t requests[] = {17, 500, 300001, 500, 16, 0};
  for (unsigned i = 0; i < sizeof(requests) / sizeof(requests[0]); i++) {
    p = realloc(p, requests[i]);
    assert(p);
    describe(p, &a);
    for (size_t j = 0; j < (requests[i] < 16 ? requests[i] : 16); j++)
      assert(p[j] == 0x43);
    if (requests[i] && requests[i] <= TEST_MAX_SMALL)
      assert(irralloc_malloc_object_size(p + 1) ==
             irralloc_malloc_usable_size(p) - 1);
  }
  __typed_alloc_v1_free(&a, p);
  irralloc_malloc_trim(0);
  struct typed_alloc_descriptor_v1 late = tag(3);
  p = __typed_alloc_v1_malloc(&late, 16);
  assert(p);
  assert(__typed_alloc_v1_isolate_type(&late) == -1 && errno == EBUSY);
  free(p);
  struct typed_alloc_descriptor_v1 zero = a;
  memset(zero.identity, 0, 32);
  assert(__typed_alloc_v1_isolate_type(&zero) == 0);
  p = __typed_alloc_v1_malloc(&zero, 0);
  assert(p);
  describe(p, &zero);
  __typed_alloc_v1_free(&zero, p);
  assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
  p = __typed_alloc_v1_malloc(&a, 500);
  assert(p);
  p = realloc(p, 700);
  assert(p);
  describe(p, &a);
  __typed_alloc_v1_free(&a, p);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    void *q = __typed_alloc_v1_malloc(&b, 16);
    assert(q);
    describe(q, &b);
    __typed_alloc_v1_free(&b, q);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
         WEXITSTATUS(status) == 0);
}
static atomic_int start;
static struct typed_alloc_descriptor_v1 concurrent;
static atomic_int race_result;
static void *register_racer(void *unused) {
  (void)unused;
  while (!atomic_load(&start)) {
  }
  int result = __typed_alloc_v1_isolate_type(&concurrent);
  assert(result == 0 || (result == -1 && errno == EBUSY));
  atomic_store(&race_result, result);
  return NULL;
}
static void *allocate_racer(void *unused) {
  (void)unused;
  while (!atomic_load(&start)) {
  }
  void *p = __typed_alloc_v1_malloc(&concurrent, 16);
  assert(p);
  describe(p, &concurrent);
  free(p);
  return NULL;
}
static void *worker(void *unused) {
  (void)unused;
  while (!atomic_load(&start)) {
  }
  for (unsigned i = 0; i < 1000; i++) {
    void *p = __typed_alloc_v1_malloc(&concurrent, 16 + i % 1500);
    assert(p);
    describe(p, &concurrent);
    __typed_alloc_v1_free(&concurrent, p);
  }
  return NULL;
}
static void quarantine_progress(const struct typed_alloc_descriptor_v1 *type) {
  /* Extended one-slot class and at most 2 MiB with alternating guards. */
  const size_t size = TEST_MAX_SMALL - 8;
  void *held[8];
  size_t count = 0;
  for (; count < sizeof(held) / sizeof(held[0]); ++count) {
    held[count] = __typed_alloc_v1_malloc(type, size);
    if (!held[count])
      break;
  }
  assert(count > 0);
  assert(!__typed_alloc_v1_malloc(type, size) && errno == ENOMEM);
  for (size_t i = 0; i < count; ++i)
    __typed_alloc_v1_free(type, held[i]);
  irralloc_malloc_trim(0);
  for (unsigned attempt = 0; attempt <= TEST_FREE_SLABS_MIN_REUSE_DELAY;
       ++attempt) {
    void *p = __typed_alloc_v1_malloc(type, size);
    if (p) {
      __typed_alloc_v1_free(type, p);
      return;
    }
    assert(errno == ENOMEM);
  }
  abort();
}
int main(int argc, char **argv) {
  if (argc == 1) {
    positive();
    return 0;
  }
  struct typed_alloc_descriptor_v1 a = tag(1), b = tag(2);
  if (strcmp(argv[1], "race") == 0) {
    for (unsigned i = 0; i < 8; i++) {
      concurrent = tag(20 + i);
      atomic_store(&start, 0);
      pthread_t select, allocate;
      assert(pthread_create(&select, NULL, register_racer, NULL) == 0);
      assert(pthread_create(&allocate, NULL, allocate_racer, NULL) == 0);
      atomic_store(&start, 1);
      assert(pthread_join(select, NULL) == 0 &&
             pthread_join(allocate, NULL) == 0);
      int result = __typed_alloc_v1_isolate_type(&concurrent);
      assert(result == atomic_load(&race_result));
      if (result == -1)
        assert(errno == EBUSY);
    }
    return 0;
  }
  if (strcmp(argv[1], "threads") == 0) {
    concurrent = a;
    assert(__typed_alloc_v1_isolate_type(&a) == 0);
    pthread_t threads[4];
    for (unsigned i = 0; i < 4; i++)
      assert(pthread_create(&threads[i], NULL, worker, NULL) == 0);
    atomic_store(&start, 1);
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
      void *p = __typed_alloc_v1_malloc(&a, 600);
      assert(p);
      __typed_alloc_v1_free(&a, p);
      _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
           WEXITSTATUS(status) == 0);
    for (unsigned i = 0; i < 4; i++)
      assert(pthread_join(threads[i], NULL) == 0);
    return 0;
  }
  if (strcmp(argv[1], "disabled") == 0 ||
      strcmp(argv[1], "registration-budget") == 0) {
    assert(__typed_alloc_v1_isolate_type(&a) == -1 && errno == ENOMEM);
    return 0;
  }
  assert(__typed_alloc_v1_isolate_type(&a) == 0);
  if (strcmp(argv[1], "quarantine-progress") == 0) {
    quarantine_progress(&a);
    return 0;
  }
  if (strcmp(argv[1], "class-budget") == 0) {
    assert(__typed_alloc_v1_malloc(&a, 500) == NULL && errno == ENOMEM);
    assert(irralloc_last_allocation_failure() == IRRALLOC_FAILURE_CAPACITY);
    void *p = malloc(500);
    assert(p);
    free(p);
    return 0;
  }
  if (strcmp(argv[1], "exhaustion") == 0) {
    void *objects[8192];
    size_t count = 0;
    while (count < 8192 &&
           (objects[count] = __typed_alloc_v1_malloc(&a, 12000)) != NULL)
      ++count;
    assert(count > 0 && count < 8192 && errno == ENOMEM);
    void *p = malloc(12000);
    assert(p);
    free(p);
    for (size_t i = 0; i < count; i++)
      free(objects[i]);
    return 0;
  }
  if (strcmp(argv[1], "map-failure") == 0 ||
      strcmp(argv[1], "commit-failure") == 0) {
    void *symbol = dlsym(RTLD_DEFAULT, "fixture_arm");
    assert(symbol);
    void (*arm)(int);
    memcpy(&arm, &symbol, sizeof(arm));
    arm(strcmp(argv[1], "map-failure") == 0 ? 1 : 7);
    assert(__typed_alloc_v1_malloc(&a, 500) == NULL && errno == ENOMEM);
    void *p = __typed_alloc_v1_malloc(&a, 500);
    assert(p);
    free(p);
    return 0;
  }
  void *p = __typed_alloc_v1_malloc(&a, 16);
  assert(p);
  if (strcmp(argv[1], "strict") == 0) {
    assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
    free(p);
  } else if (strcmp(argv[1], "wrong") == 0)
    __typed_alloc_v1_free(&b, p);
  else if (strcmp(argv[1], "double") == 0) {
    free(p);
    free(p);
  } else
    abort();
  return 99;
}
