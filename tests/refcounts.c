#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#ifndef TEST_MAX_SMALL
#define TEST_MAX_SMALL 131072
#endif
#ifndef TEST_CANARY
#define TEST_CANARY 8
#endif
#ifndef TEST_MIN_DELAY
#define TEST_MIN_DELAY 16
#endif
static struct typed_alloc_descriptor_v1 tag(void) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = 1,
                                        .object_size = 8,
                                        .object_alignment = 8,
                                        .canonical_type = "reference-fixture"};
  d.identity[0] = 0xad;
  d.identity[31] = 0x73;
  return d;
}
static void check(const unsigned char *p, size_t n, unsigned char value) {
  for (size_t i = 0; i < n; i++)
    assert(p[i] == value);
}
static void queries(unsigned char *p, size_t usable,
                    const struct typed_alloc_descriptor_v1 *d) {
  assert(irralloc_malloc_usable_size(p) == usable);
  assert(irralloc_malloc_object_size(p) == usable);
  if (usable <= TEST_MAX_SMALL - TEST_CANARY)
    assert(irralloc_malloc_object_size_fast(p) == usable);
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(actual.canonical_type == NULL);
  assert(memcmp(actual.identity, d->identity, sizeof(actual.identity)) == 0);
  size_t required = __typed_alloc_v1_canonical_type(p, NULL, 0);
  char text[128];
  assert(required == strlen(d->canonical_type) + 1 && required <= sizeof(text));
  assert(__typed_alloc_v1_canonical_type(p, text, sizeof(text)) == required);
  assert(strcmp(text, d->canonical_type) == 0);
}
static void typed_positive(unsigned mask, int isolated) {
  struct typed_alloc_descriptor_v1 d = tag();
  errno = EDOM;
  assert(__typed_alloc_v1_set_type_checking(mask) == 0 && errno == EDOM);
  assert(__typed_alloc_v1_type_checking() == mask);
  assert(__typed_alloc_v1_set_type_checking(mask) == -1 && errno == EALREADY);
  if (isolated)
    assert(__typed_alloc_v1_isolate_type(&d) == 0);
  const size_t sizes[] = {0, 16, 500, TEST_MAX_SMALL - TEST_CANARY, 300001};
  for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); i++) {
    size_t n = sizes[i];
    unsigned char *p = __typed_alloc_v1_malloc(&d, n);
    assert(p);
    size_t usable = irralloc_malloc_usable_size(p);
    memset(p, 0x69, n);
    errno = EDOM;
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_refcount_inc(&d, p);
    assert(errno == EDOM);
    __typed_alloc_v1_free(&d, p);
    queries(p, usable, &d);
    if (n > 1 && n <= TEST_MAX_SMALL - TEST_CANARY)
      assert(irralloc_malloc_object_size(p + 1) == usable - 1);
    check(p, n, 0x69);
    __typed_alloc_v1_refcount_dec(&d, p);
    check(p, n, 0x69);
    /* Copy an already counted reference while the owner has retired. */
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
    check(p, n, 0x69);
    irralloc_malloc_trim(0);
    queries(p, usable, &d);
    check(p, n, 0x69);
    __typed_alloc_v1_refcount_dec(&d, p);
    p = __typed_alloc_v1_malloc(&d, n);
    assert(p);
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
    memset(p, 0x52, n);
    check(p, n, 0x52);
    __typed_alloc_v1_free(&d, p);
  }
  void *plain = irralloc_malloc(37);
  assert(plain);
  irralloc_refcount_inc(plain);
  irralloc_free(plain);
  assert(irralloc_malloc_usable_size(plain) >= 37);
  irralloc_refcount_dec(plain);
  for (unsigned legacy = 0; legacy < 2; legacy++) {
    unsigned char *p = legacy ? irralloc_pvalloc(37) : irralloc_valloc(37);
    assert(p && (uintptr_t)p % 4096 == 0);
    size_t usable = irralloc_malloc_usable_size(p);
    p[0] = 0x28;
    irralloc_refcount_inc(p);
    irralloc_free(p);
    irralloc_malloc_trim(0);
    assert(p[0] == 0x28 && irralloc_malloc_usable_size(p) == usable);
    irralloc_refcount_dec(p);
  }
  irralloc_refcount_inc(NULL);
  irralloc_refcount_dec(NULL);
  __typed_alloc_v1_refcount_inc((void *)(uintptr_t)1, NULL);
  __typed_alloc_v1_refcount_dec((void *)(uintptr_t)1, NULL);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    assert(__typed_alloc_v1_type_checking() == mask);
    assert(__typed_alloc_v1_set_type_checking(mask) == -1 && errno == EALREADY);
    void *p = __typed_alloc_v1_malloc(&d, 500);
    assert(p);
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
         WEXITSTATUS(status) == 0);
}
static void moves(void) {
  const size_t sizes[] = {
      0, 16, 500, TEST_MAX_SMALL - TEST_CANARY, 300001, 40UL * 1024 * 1024};
  for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); i++) {
    size_t n = sizes[i],
           new_size = n > 1000000 ? 65UL * 1024 * 1024 : n + 400001;
    unsigned char *p = irralloc_malloc(n);
    assert(p);
    memset(p, 0x67, n);
    irralloc_refcount_inc(p);
    unsigned char *q = irralloc_realloc(p, new_size);
    assert(q && q != p);
    check(p, n, 0x67);
    check(q, n, 0x67);
    /* The old address must not be recycled during arbitrary allocator activity.
     */
    for (unsigned k = 0; k < 100; k++) {
      void *other = irralloc_malloc(n);
      assert(other && other != p);
      irralloc_free(other);
    }
    irralloc_malloc_trim(0);
    check(p, n, 0x67);
    irralloc_refcount_dec(p);
    irralloc_free(q);
  }
  unsigned char *p = irralloc_malloc(500);
  assert(p);
  memset(p, 0x76, 500);
  irralloc_refcount_inc(p);
  assert(irralloc_realloc(p, 501) == p);
  irralloc_free(p);
  check(p, 500, 0x76);
  irralloc_refcount_dec(p);
  p = irralloc_malloc(40UL * 1024 * 1024);
  assert(p);
  p[40UL * 1024 * 1024 - 1] = 0x49;
  irralloc_refcount_inc(p);
  assert(irralloc_realloc(p, 20UL * 1024 * 1024) == p);
  assert(p[40UL * 1024 * 1024 - 1] == 0x49);
  irralloc_free(p);
  assert(p[40UL * 1024 * 1024 - 1] == 0x49);
  irralloc_refcount_dec(p);
  p = irralloc_aligned_alloc(65536, 17);
  assert(p);
  memset(p, 0x44, 17);
  irralloc_refcount_inc(p);
  unsigned char *q = irralloc_realloc(p, 501);
  assert(q && q != p);
  check(p, 17, 0x44);
  check(q, 17, 0x44);
  irralloc_refcount_dec(p);
  irralloc_free(q);
}
static void failure(void) {
  unsigned char *p = irralloc_malloc(500);
  assert(p);
  memset(p, 0x61, 500);
  irralloc_refcount_inc(p);
  errno = 0;
  assert(!irralloc_realloc(p, SIZE_MAX) && errno == ENOMEM);
  check(p, 500, 0x61);
  irralloc_refcount_dec(p);
  irralloc_free(p);
}
static unsigned char *shared;
static atomic_int ready, go;
static void *worker(void *unused) {
  (void)unused;
  atomic_fetch_add(&ready, 1);
  while (!atomic_load(&go))
    sched_yield();
  for (unsigned i = 0; i < 20000; i++) {
    irralloc_refcount_inc(shared);
    irralloc_refcount_dec(shared);
  }
  irralloc_refcount_dec(shared);
  return NULL;
}
static void threaded(void) {
  shared = irralloc_malloc(500);
  assert(shared);
  memset(shared, 0x73, 500);
  irralloc_refcount_inc(shared); /* main owns one extra reference */
  pthread_t t[4];
  for (unsigned i = 0; i < 4; i++) {
    irralloc_refcount_inc(shared);
    assert(pthread_create(&t[i], NULL, worker, NULL) == 0);
  }
  while (atomic_load(&ready) != 4)
    sched_yield();
  irralloc_free(shared);
  atomic_store(&go, 1);
  for (unsigned i = 0; i < 4; i++)
    assert(pthread_join(t[i], NULL) == 0);
  check(shared, 500, 0x73);
  irralloc_refcount_dec(shared);
}
static void late_policy(unsigned mask, int decrement) {
  int ready_pipe[2], release_pipe[2];
  assert(pipe(ready_pipe) == 0 && pipe(release_pipe) == 0);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    struct typed_alloc_descriptor_v1 d = tag();
    void *p = __typed_alloc_v1_malloc(&d, 500);
    assert(p && __typed_alloc_v1_type_checking() == 0);
    if (decrement)
      irralloc_refcount_inc(p);
    char byte = 0;
    assert(write(ready_pipe[1], &byte, 1) == 1);
    assert(read(release_pipe[0], &byte, 1) == 1);
    assert(__typed_alloc_v1_type_checking() == mask);
    if (decrement)
      irralloc_refcount_dec(p);
    else
      irralloc_refcount_inc(p);
    _exit(99);
  }
  char byte;
  assert(read(ready_pipe[0], &byte, 1) == 1);
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  assert(write(release_pipe[1], &byte, 1) == 1);
  int status;
  assert(waitpid(child, &status, 0) == child && WIFSIGNALED(status) &&
         WTERMSIG(status) == SIGABRT);
  close(ready_pipe[0]);
  close(ready_pipe[1]);
  close(release_pipe[0]);
  close(release_pipe[1]);
}
static atomic_int resizing;
static void *resize_worker(void *reference_arg) {
  int counted = (uintptr_t)reference_arg != 0;
  for (unsigned i = 0; i < 32; i++) {
    size_t old_size = i % 2 ? 300001 : 500;
    unsigned char *p = irralloc_malloc(old_size);
    assert(p);
    p[0] = 0x72;
    if (counted)
      irralloc_refcount_inc(p);
    atomic_store(&resizing, 1);
    unsigned char *q = irralloc_realloc(p, 2000001);
    assert(q && q != p && q[0] == 0x72);
    if (counted) {
      assert(p[0] == 0x72);
      irralloc_refcount_dec(p);
    }
    irralloc_free(q);
  }
  return NULL;
}
static void concurrent_fork(void) {
  pthread_t t[4];
  for (unsigned i = 0; i < 4; i++)
    assert(pthread_create(&t[i], NULL, resize_worker,
                          (void *)(uintptr_t)(i % 2)) == 0);
  while (!atomic_load(&resizing))
    sched_yield();
  for (unsigned i = 0; i < 16; i++) {
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
      unsigned char *p = irralloc_malloc(16);
      assert(p);
      p[0] = 0x54;
      irralloc_refcount_inc(p);
      unsigned char *q = irralloc_realloc(p, 300001);
      assert(q && q != p && q[0] == 0x54 && p[0] == 0x54);
      irralloc_refcount_dec(p);
      irralloc_free(q);
      _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
           WEXITSTATUS(status) == 0);
  }
  for (unsigned i = 0; i < 4; i++)
    assert(pthread_join(t[i], NULL) == 0);
}
static void delay(void) {
  size_t n = TEST_MAX_SMALL - TEST_CANARY;
  void *p = irralloc_malloc(n);
  assert(p);
  irralloc_free(p);
  for (unsigned i = 0; i < TEST_MIN_DELAY; i++) {
    void *q = irralloc_malloc(n);
    assert(q && q != p);
    irralloc_free(q);
  }
}
static void negative(const char *mode, unsigned mask, size_t n) {
  struct typed_alloc_descriptor_v1 d = tag(), wrong = d;
  wrong.identity[0] ^= 1;
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  unsigned char *p = __typed_alloc_v1_malloc(&d, n);
  assert(p);
  if (strncmp(mode, "unknown-", 8) == 0) {
    __typed_alloc_v1_free(&d, p);
    p = __typed_alloc_v1_malloc(NULL, n);
    assert(p);
    if (strcmp(mode, "unknown-inc") == 0)
      irralloc_refcount_inc(p);
    else {
      __typed_alloc_v1_refcount_inc(NULL, p);
      irralloc_refcount_dec(p);
    }
  } else if (strcmp(mode, "strict-inc") == 0)
    irralloc_refcount_inc(p);
  else if (strcmp(mode, "strict-dec") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    irralloc_refcount_dec(p);
  } else if (strcmp(mode, "wrong-inc") == 0)
    __typed_alloc_v1_refcount_inc(&wrong, p);
  else if (strcmp(mode, "wrong-dec") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_refcount_dec(&wrong, p);
  } else if (strcmp(mode, "underflow") == 0)
    __typed_alloc_v1_refcount_dec(&d, p);
  else if (strcmp(mode, "interior") == 0)
    __typed_alloc_v1_refcount_inc(&d, p + 1);
  else if (strcmp(mode, "retired-free") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(&d, p);
    __typed_alloc_v1_free(&d, p);
  } else if (strcmp(mode, "retired-realloc") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(&d, p);
    (void)__typed_alloc_v1_realloc(&d, p, n + 1);
  } else if (strcmp(mode, "released-dec") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
  } else if (strncmp(mode, "released-query-", 15) == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
    if (strcmp(mode + 15, "usable") == 0)
      (void)irralloc_malloc_usable_size(p);
    else if (strcmp(mode + 15, "object") == 0)
      (void)irralloc_malloc_object_size(p);
    else if (strcmp(mode + 15, "describe") == 0) {
      struct typed_alloc_descriptor_v1 out;
      (void)__typed_alloc_v1_describe(p, &out);
    } else
      (void)__typed_alloc_v1_canonical_type(p, NULL, 0);
  } else if (strcmp(mode, "released-inc") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(&d, p);
    __typed_alloc_v1_refcount_dec(&d, p);
    __typed_alloc_v1_refcount_inc(&d, p);
  } else
    abort();
}
int main(int argc, char **argv) {
  assert(argc >= 2);
  if (strcmp(argv[1], "positive") == 0) {
    assert(argc == 3);
    typed_positive((unsigned)fixture_number(argv[2], 10, TYPED_ALLOC_CHECK_ALL),
                   0);
  } else if (strcmp(argv[1], "isolated") == 0) {
    assert(argc == 3);
    typed_positive((unsigned)fixture_number(argv[2], 10, TYPED_ALLOC_CHECK_ALL),
                   1);
  } else if (strcmp(argv[1], "compatible") == 0) {
    struct typed_alloc_descriptor_v1 d = tag();
    void *p = __typed_alloc_v1_malloc(&d, 500);
    assert(p);
    irralloc_refcount_inc(p);
    __typed_alloc_v1_free(&d, p);
    irralloc_refcount_dec(p);
    p = __typed_alloc_v1_malloc(NULL, 500);
    assert(p);
    irralloc_refcount_inc(p);
    __typed_alloc_v1_free(NULL, p);
    irralloc_refcount_dec(p);
  } else if (strcmp(argv[1], "moves") == 0)
    moves();
  else if (strcmp(argv[1], "failure") == 0)
    failure();
  else if (strcmp(argv[1], "threads") == 0)
    threaded();
  else if (strcmp(argv[1], "concurrent-fork") == 0)
    concurrent_fork();
  else if (strcmp(argv[1], "late-inc") == 0 ||
           strcmp(argv[1], "late-dec") == 0) {
    assert(argc == 3);
    late_policy((unsigned)fixture_number(argv[2], 10, TYPED_ALLOC_CHECK_ALL),
                strcmp(argv[1], "late-dec") == 0);
  } else if (strcmp(argv[1], "delay") == 0)
    delay();
  else if (strcmp(argv[1], "manual") == 0) {
    assert(__typed_alloc_v1_set_strict_refcount_type_checking(2) == -1 &&
           errno == EINVAL);
    assert(__typed_alloc_v1_set_strict_refcount_type_checking(1) == 0);
    assert(__typed_alloc_v1_type_checking() == TYPED_ALLOC_CHECK_REFCOUNT);
    assert(__typed_alloc_v1_set_strict_refcount_type_checking(0) == -1 &&
           errno == EALREADY);
  } else if (strcmp(argv[1], "exhaustion") == 0) {
    void *held[2000];
    for (unsigned i = 0; i < 2000; i++) {
      held[i] = irralloc_malloc(500);
      assert(held[i]);
      irralloc_refcount_inc(held[i]);
    }
    return 99;
  } else {
    assert(argc == 4);
    negative(argv[1],
             (unsigned)fixture_number(argv[2], 10, TYPED_ALLOC_CHECK_ALL),
             (size_t)fixture_number(argv[3], 10, SIZE_MAX - 1));
    return 99;
  }
  return 0;
}
