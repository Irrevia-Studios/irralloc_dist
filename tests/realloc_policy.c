#define _GNU_SOURCE
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef TEST_ISOLATION
#define TEST_ISOLATION 1
#endif
static const struct typed_alloc_descriptor_v1 unknown = {.abi_version = 1};
static struct typed_alloc_descriptor_v1 tag(unsigned suffix) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .object_size = 4,
                                        .object_alignment = 4,
                                        .canonical_type = "realloc-policy-int"};
  d.identity[0] = 0x81;
  d.identity[31] = (unsigned char)suffix;
  return d;
}
static void recorded(void *p, const struct typed_alloc_descriptor_v1 *d) {
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(actual.flags == d->flags &&
         memcmp(actual.identity, d->identity, 32) == 0);
  assert(actual.object_size == d->object_size &&
         actual.object_alignment == d->object_alignment);
  assert(actual.canonical_type == NULL);
}
static void choose(unsigned mask) {
  assert(__typed_alloc_v1_type_checking() == 0);
  assert(__typed_alloc_v1_set_type_checking(8) == -1 && errno == EINVAL);
  assert(__typed_alloc_v1_set_type_checking(UINT32_MAX) == -1 &&
         errno == EINVAL);
  errno = EDOM;
  assert(__typed_alloc_v1_set_type_checking(mask) == 0 && errno == EDOM);
  assert(__typed_alloc_v1_type_checking() == mask);
  for (unsigned next = 0; next < 4; ++next)
    assert(__typed_alloc_v1_set_type_checking(next) == -1 && errno == EALREADY);
  assert(__typed_alloc_v1_set_strict_free_type_checking(0) == -1 &&
         errno == EALREADY);
}
static void check_pattern(const unsigned char *p, size_t count) {
  for (size_t i = 0; i < count; ++i)
    assert(p[i] == 0x6c);
}
static void sequence(const struct typed_alloc_descriptor_v1 *allocation,
                     const struct typed_alloc_descriptor_v1 *supplied,
                     int standard) {
  unsigned char *p = __typed_alloc_v1_malloc(allocation, 500);
  assert(p);
  memset(p, 0x6c, 500);
  const size_t sizes[] = {501, 300001, 600001, 700, 17, 0};
  size_t preserved = 500;
  for (size_t i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
    void *prior = p;
    p = standard ? realloc(p, sizes[i])
                 : __typed_alloc_v1_realloc(supplied, p, sizes[i]);
    assert(p);
    if (i == 0)
      assert(p == prior);
    preserved = preserved < sizes[i] ? preserved : sizes[i];
    check_pattern(p, preserved);
    recorded(p, allocation);
  }
  __typed_alloc_v1_free(allocation, p);
  p = __typed_alloc_v1_malloc(allocation, 40UL * 1024 * 1024);
  assert(p);
  memset(p, 0x6c, 32);
  const size_t large[] = {65UL * 1024 * 1024, 20UL * 1024 * 1024,
                          35UL * 1024 * 1024, 500};
  for (size_t i = 0; i < sizeof(large) / sizeof(large[0]); ++i) {
    p = standard ? realloc(p, large[i])
                 : __typed_alloc_v1_realloc(supplied, p, large[i]);
    assert(p);
    check_pattern(p, 32);
    recorded(p, allocation);
  }
  __typed_alloc_v1_free(allocation, p);
}
static void positive(unsigned mask) {
  struct typed_alloc_descriptor_v1 d = tag(1), zero = tag(2);
  memset(zero.identity, 0, 32);
  sequence(&d, &d, 0);
  sequence(&zero, &zero, 0);
  sequence(&unknown, &unknown, 0);
  if (!(mask & TYPED_ALLOC_CHECK_REALLOC)) {
    sequence(&unknown, NULL, 1);
    sequence(&d, NULL, 1);
    sequence(&d, NULL, 0);
    sequence(&d, &unknown, 0);
    sequence(&zero, NULL, 1);
  }
  void *p = __typed_alloc_v1_realloc(&d, NULL, 500);
  assert(p);
  recorded(p, &d);
  unsigned char *bytes = p;
  memset(bytes, 0x6c, 500);
  assert(!__typed_alloc_v1_realloc(&d, p, SIZE_MAX) && errno == ENOMEM);
  check_pattern(p, 500);
  recorded(p, &d);
  assert(!__typed_alloc_v1_reallocarray(&d, p, SIZE_MAX, 2) && errno == ENOMEM);
  check_pattern(p, 500);
  recorded(p, &d);
  p = __typed_alloc_v1_reallocarray(&d, p, 3, 100001);
  assert(p);
  recorded(p, &d);
  p = __typed_alloc_v1_reallocarray(&d, p, 0, SIZE_MAX);
  assert(p);
  recorded(p, &d);
  __typed_alloc_v1_free(&d, p);
  p = __typed_alloc_v1_reallocarray(&d, NULL, 3, 37);
  assert(p);
  recorded(p, &d);
  __typed_alloc_v1_free(&d, p);
  p = __typed_alloc_v1_malloc(&d, 17);
  assert(p);
  if (!(mask & TYPED_ALLOC_CHECK_FREE))
    free(p);
  else
    __typed_alloc_v1_free(&d, p);
  if (TEST_ISOLATION) {
    struct typed_alloc_descriptor_v1 isolated = tag(3);
    assert(__typed_alloc_v1_isolate_type(&isolated) == 0);
    sequence(&isolated, &isolated, 0);
    if (!(mask & TYPED_ALLOC_CHECK_REALLOC))
      sequence(&isolated, NULL, 1);
  }
}
static atomic_int ready, start, wins;
static atomic_uint winner;
static void *contend(void *arg) {
  unsigned mask = (unsigned)((uintptr_t)arg % 4);
  atomic_fetch_add(&ready, 1);
  while (!atomic_load(&start))
    sched_yield();
  errno = EDOM;
  int result = __typed_alloc_v1_set_type_checking(mask);
  if (result == 0) {
    assert(errno == EDOM);
    atomic_fetch_add(&wins, 1);
    atomic_store(&winner, mask);
  } else
    assert(result == -1 && errno == EALREADY);
  return NULL;
}
static void racing(void) {
  pthread_t threads[12];
  for (uintptr_t i = 0; i < 12; ++i)
    assert(pthread_create(&threads[i], NULL, contend, (void *)i) == 0);
  while (atomic_load(&ready) != 12)
    sched_yield();
  atomic_store(&start, 1);
  for (int i = 0; i < 4; ++i) {
    pid_t child = fork();
    assert(child >= 0);
    if (!child) {
      int result = __typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_BOTH);
      assert(result == -1 && (errno == EALREADY || errno == EPERM));
      void *p = realloc(NULL, 37);
      assert(p);
      free(p);
      _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
  }
  for (int i = 0; i < 12; ++i)
    assert(pthread_join(threads[i], NULL) == 0);
  assert(atomic_load(&wins) == 1);
  unsigned mask = atomic_load(&winner);
  assert(__typed_alloc_v1_type_checking() == mask);
  positive(mask);
}
static void failure(const char *mode) {
  struct typed_alloc_descriptor_v1 d = tag(1);
  size_t initial =
      strcmp(mode, "failure-large") == 0 ? 40UL * 1024 * 1024 : 500;
  unsigned char *p = __typed_alloc_v1_malloc(&d, initial);
  assert(p);
  memset(p, 0x6c, 32);
  void *symbol = dlsym(RTLD_DEFAULT, "fixture_arm");
  assert(symbol);
  void (*arm)(int);
  memcpy(&arm, &symbol, sizeof(arm));
  arm(1);
  size_t wanted = initial == 500 ? 300001 : 65UL * 1024 * 1024;
  assert(!__typed_alloc_v1_realloc(&d, p, wanted) && errno == ENOMEM);
  recorded(p, &d);
  check_pattern(p, 32);
  __typed_alloc_v1_free(&d, p);
}
int main(int argc, char **argv) {
  assert(argc >= 3);
  unsigned mask = (unsigned)fixture_number(argv[1], 10, 3);
  const char *mode = argv[2];
  if (strcmp(mode, "race") == 0) {
    racing();
    return 0;
  }
  if (strcmp(mode, "default") == 0) {
    assert(__typed_alloc_v1_type_checking() == 0);
    positive(0);
    return 0;
  }
  choose(mask);
  if (strcmp(mode, "positive") == 0) {
    positive(mask);
    return 0;
  }
  if (strcmp(mode, "fork") == 0) {
    pid_t child = fork();
    assert(child >= 0);
    if (!child) {
      assert(__typed_alloc_v1_type_checking() == mask);
      assert(__typed_alloc_v1_set_type_checking(mask) == -1 &&
             errno == EALREADY);
      positive(mask);
      _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    return 0;
  }
  if (strcmp(mode, "readonly") == 0) {
    assert(argc == 4);
    uintptr_t offset = (uintptr_t)fixture_number(argv[3], 16, UINTPTR_MAX);
    void *symbol = dlsym(RTLD_DEFAULT, "__typed_alloc_v1_set_type_checking");
    assert(symbol);
    Dl_info info;
    assert(dladdr(symbol, &info));
    assert(offset <= UINTPTR_MAX - (uintptr_t)info.dli_fbase);
    void *descriptor = (void *)((uintptr_t)info.dli_fbase + offset);
    void *shared;
    memcpy(&shared, (unsigned char *)descriptor + TEST_POLICY_SHARED,
           sizeof(shared));
    volatile unsigned char *page = (unsigned char *)shared + TEST_POLICY_CHOICE;
    assert((uintptr_t)shared % 4096 == 0);
    unsigned char saved = *page;
    *page = saved;
    return 99;
  }
  if (strncmp(mode, "failure-", 8) == 0) {
    failure(mode);
    return 0;
  }
  struct typed_alloc_descriptor_v1 a = tag(1), b = tag(2);
  if (strstr(mode, "zero-digest"))
    memset(a.identity, 0, 32);
  if (strstr(mode, "isolated"))
    assert(__typed_alloc_v1_isolate_type(&a) == 0);
  size_t initial = strstr(mode, "large")       ? 300001
                   : strstr(mode, "remap")     ? 40UL * 1024 * 1024
                   : strstr(mode, "zero-size") ? 0
                                               : 500;
  const struct typed_alloc_descriptor_v1 *allocated =
      strstr(mode, "untyped") ? NULL : &a;
  void *p = __typed_alloc_v1_malloc(allocated, initial);
  assert(p);
  size_t wanted = strstr(mode, "zero-size") ? 0
                  : strstr(mode, "same")    ? 501
                  : strstr(mode, "remap")   ? 65UL * 1024 * 1024
                                            : 700;
  if (strstr(mode, "over-aligned")) {
    __typed_alloc_v1_free(allocated, p);
    p = irralloc_aligned_alloc(8192, 4097);
    assert(p);
    (void)__typed_alloc_v1_realloc(&a, p, 4097);
    return 99;
  }
  if (strcmp(mode, "interior") == 0)
    p = (unsigned char *)p + 1;
  if (strcmp(mode, "freed") == 0)
    __typed_alloc_v1_free(allocated, p);
  if (strcmp(mode, "free-zero") == 0) {
    free(p);
    return 99;
  }
  if (strcmp(mode, "strict-ordinary") == 0) {
    (void)realloc(p, wanted);
    return 99;
  }
  if (strcmp(mode, "strict-array") == 0) {
    (void)reallocarray(p, 3, 37);
    return 99;
  }
  const struct typed_alloc_descriptor_v1 *supplied =
      strstr(mode, "strict-zero")      ? NULL
      : strstr(mode, "strict-unknown") ? &unknown
      : strstr(mode, "untyped")        ? &a
                                       : &b;
  if (strcmp(mode, "interior") == 0 || strcmp(mode, "freed") == 0)
    supplied = &a;
  if (strstr(mode, "overflow"))
    (void)__typed_alloc_v1_reallocarray(supplied, p, SIZE_MAX, 2);
  else
    (void)__typed_alloc_v1_realloc(supplied, p,
                                   strstr(mode, "huge") ? SIZE_MAX : wanted);
  return 99;
}
