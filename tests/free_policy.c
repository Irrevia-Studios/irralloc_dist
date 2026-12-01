/* Independent checks of type-0 compatibility and the one-shot process policy.
 */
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

/* C23 deallocator aliases are supplied by this DSO even with C17 headers. */
extern void free_sized(void *, size_t);
extern void free_aligned_sized(void *, size_t, size_t);
static struct typed_alloc_descriptor_v1 unknown = {.abi_version = 1,
                                                   .canonical_type = "unknown"};
static struct typed_alloc_descriptor_v1 tag(unsigned suffix) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .object_size = 4,
                                        .object_alignment = 4,
                                        .canonical_type = "policy-fixture-int"};
  d.identity[0] = 0x7a;
  d.identity[31] = (unsigned char)suffix;
  return d;
}
static void *typed(const struct typed_alloc_descriptor_v1 *d, size_t n) {
  void *p = __typed_alloc_v1_malloc(d, n);
  assert(p);
  return p;
}
static void identity(void *p, const struct typed_alloc_descriptor_v1 *d) {
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(actual.flags == d->flags &&
         memcmp(actual.identity, d->identity, 32) == 0);
}
static void frozen(int selected) {
  errno = EDOM;
  assert(__typed_alloc_v1_set_strict_free_type_checking(selected) == -1 &&
         errno == EALREADY);
  errno = EDOM;
  assert(__typed_alloc_v1_set_strict_free_type_checking(!selected) == -1 &&
         errno == EALREADY);
}
static void choose(int selected) {
  errno = EDOM;
  assert(__typed_alloc_v1_set_strict_free_type_checking(2) == -1 &&
         errno == EINVAL);
  errno = EDOM;
  assert(__typed_alloc_v1_set_strict_free_type_checking(-1) == -1 &&
         errno == EINVAL);
  errno = EDOM;
  assert(__typed_alloc_v1_set_strict_free_type_checking(selected) == 0 &&
         errno == EDOM);
  frozen(selected);
}
static void realloc_identity(void) {
  struct typed_alloc_descriptor_v1 d = tag(1);
  unsigned char *p = typed(&d, 500);
  memset(p, 0x63, 500);
  unsigned char *same = realloc(p, 501);
  assert(same == p);
  p = same;
  const size_t requests[] = {300001, 600001, 700, 17};
  for (size_t i = 0; i < sizeof(requests) / sizeof(requests[0]); i++) {
    p = realloc(p, requests[i]);
    assert(p);
    identity(p, &d);
    size_t count = requests[i] < 500 ? requests[i] : 500;
    for (size_t j = 0; j < count; j++)
      assert(p[j] == 0x63);
  }
  p = realloc(p, 0);
  assert(p);
  identity(p, &d);
  __typed_alloc_v1_free(&d, p);
  p = typed(&d, 40UL * 1024 * 1024);
  memset(p, 0x74, 16);
  const size_t large[] = {65UL * 1024 * 1024, 20UL * 1024 * 1024,
                          35UL * 1024 * 1024};
  for (size_t i = 0; i < sizeof(large) / sizeof(large[0]); i++) {
    p = realloc(p, large[i]);
    assert(p);
    identity(p, &d);
    for (size_t j = 0; j < 16; j++)
      assert(p[j] == 0x74);
  }
  __typed_alloc_v1_free(&d, p);
  p = realloc(NULL, 37);
  assert(p);
  identity(p, &unknown);
  free(p);
}
static void compatible(void) {
  struct typed_alloc_descriptor_v1 d = tag(1), zero_digest = d;
  memset(zero_digest.identity, 0, 32);
  zero_digest.canonical_type = "known-zero-digest";
  const size_t lengths[] = {0, 16, 500, 300001};
  for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); i++) {
    void *p = typed(&d, lengths[i]);
    errno = EDOM;
    free(p);
    assert(errno == EDOM);
    p = typed(&d, lengths[i]);
    irralloc_free(p);
    p = typed(&d, lengths[i]);
    __typed_alloc_v1_free(NULL, p);
    p = typed(&d, lengths[i]);
    __typed_alloc_v1_free(&unknown, p);
    p = typed(&d, lengths[i]);
    __typed_alloc_v1_free_checked(&unknown, p);
    p = typed(&d, lengths[i]);
    __typed_alloc_v1_free(&d, p);
    p = typed(&zero_digest, lengths[i]);
    __typed_alloc_v1_free(&zero_digest, p);
    p = typed(&zero_digest, lengths[i]);
    __typed_alloc_v1_free(NULL, p);
  }
  void *p = typed(&d, 500);
  free_sized(p, 500);
  p = typed(&d, 500);
  free_aligned_sized(p, 16, 500);
  p = malloc(37);
  assert(p);
  __typed_alloc_v1_free(&unknown, p);
  p = typed(NULL, 37);
  __typed_alloc_v1_free_checked(NULL, p);
  realloc_identity();
}
static void strict_positive(void) {
  struct typed_alloc_descriptor_v1 d = tag(1), zero_digest = d;
  memset(zero_digest.identity, 0, 32);
  zero_digest.canonical_type = "known-zero-digest";
  const size_t lengths[] = {0, 16, 500, 300001};
  for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); i++) {
    void *p = typed(&d, lengths[i]);
    __typed_alloc_v1_free(&d, p);
    p = typed(&d, lengths[i]);
    __typed_alloc_v1_free_checked(&d, p);
    p = typed(&zero_digest, lengths[i]);
    __typed_alloc_v1_free(&zero_digest, p);
    p = irralloc_malloc(lengths[i]);
    assert(p);
    irralloc_free(p);
    p = typed(&unknown, lengths[i]);
    __typed_alloc_v1_free(NULL, p);
    p = typed(NULL, lengths[i]);
    __typed_alloc_v1_free_checked(&unknown, p);
  }
  void *p = malloc(500);
  assert(p);
  free_sized(p, 500);
  p = aligned_alloc(64, 512);
  assert(p);
  free_aligned_sized(p, 64, 512);
  free(NULL);
  irralloc_free(NULL);
  irralloc_free_sized(NULL, SIZE_MAX);
  irralloc_free_aligned_sized(NULL, 0, SIZE_MAX);
  __typed_alloc_v1_free((void *)(uintptr_t)1, NULL);
  __typed_alloc_v1_free_checked((void *)(uintptr_t)1, NULL);
  realloc_identity();
}
static void inheritance(int selected) {
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    frozen(selected);
    if (selected)
      strict_positive();
    else
      compatible();
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
         WEXITSTATUS(status) == 0);
}
static atomic_int start = 0, successes = 0, failures = 0, winner = -1;
static int race_kind = 0;
static void *contend(void *opaque) {
  int value = race_kind < 0 ? (int)((uintptr_t)opaque & 1) : race_kind;
  while (!atomic_load(&start))
    sched_yield();
  errno = EDOM;
  if (__typed_alloc_v1_set_strict_free_type_checking(value) == 0) {
    assert(errno == EDOM);
    atomic_store(&winner, value);
    atomic_fetch_add(&successes, 1);
  } else {
    assert(errno == EALREADY);
    atomic_fetch_add(&failures, 1);
  }
  return NULL;
}
static void racing(int kind) {
  race_kind = kind;
  pthread_t threads[12];
  for (uintptr_t i = 0; i < 12; i++)
    assert(pthread_create(&threads[i], NULL, contend, (void *)i) == 0);
  atomic_store(&start, 1);
  for (int i = 0; i < 4; i++) {
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
      int r = __typed_alloc_v1_set_strict_free_type_checking(1);
      assert(r == -1 && (errno == EALREADY || errno == EPERM));
      void *p = irralloc_malloc(37);
      assert(p);
      irralloc_free(p);
      _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
           WEXITSTATUS(status) == 0);
  }
  for (int i = 0; i < 12; i++)
    assert(pthread_join(threads[i], NULL) == 0);
  assert(atomic_load(&successes) == 1 && atomic_load(&failures) == 11);
  int selected = atomic_load(&winner);
  assert(selected == 0 || selected == 1);
  frozen(selected);
  if (selected)
    strict_positive();
  else
    compatible();
  inheritance(selected);
}
static void readonly_page(int selected, const char *offset_text) {
  uintptr_t offset = (uintptr_t)fixture_number(offset_text, 16, UINTPTR_MAX);
  assert(offset != 0);
  void *symbol =
      dlsym(RTLD_DEFAULT, "__typed_alloc_v1_set_strict_free_type_checking");
  assert(symbol);
  Dl_info information;
  assert(dladdr(symbol, &information) != 0);
  assert(offset <= UINTPTR_MAX - (uintptr_t)information.dli_fbase);
  void *descriptor = (void *)((uintptr_t)information.dli_fbase + offset);
  void *shared;
  memcpy(&shared, (unsigned char *)descriptor + TEST_POLICY_SHARED,
         sizeof(shared));
  volatile unsigned char *page = (unsigned char *)shared + TEST_POLICY_CHOICE;
  assert((uintptr_t)shared % 4096 == 0);
  choose(selected);
  /* Even a same-value store must fault once the policy page is read-only. */
  unsigned char value = *page;
  *page = value;
}
int main(int argc, char **argv) {
  assert(argc >= 2);
  const char *mode = argv[1];
  void *warm = irralloc_malloc(1);
  assert(warm);
  irralloc_free(warm);
  if (strcmp(mode, "compatible") == 0) {
    compatible();
    return 0;
  }
  if (strcmp(mode, "locked-off") == 0) {
    choose(0);
    compatible();
    inheritance(0);
    return 0;
  }
  if (strcmp(mode, "locked-on") == 0) {
    choose(1);
    strict_positive();
    inheritance(1);
    return 0;
  }
  if (strcmp(mode, "race-mixed") == 0) {
    racing(-1);
    return 0;
  }
  if (strcmp(mode, "race-off") == 0) {
    racing(0);
    return 0;
  }
  if (strcmp(mode, "race-on") == 0) {
    racing(1);
    return 0;
  }
  if (strncmp(mode, "readonly-", 9) == 0) {
    assert(argc == 3);
    readonly_page(strcmp(mode, "readonly-on") == 0, argv[2]);
    return 99;
  }
  if (strcmp(mode, "protect-failure") == 0) {
    void *symbol = dlsym(RTLD_DEFAULT, "fixture_arm");
    assert(symbol);
    void (*arm)(int);
    memcpy(&arm, &symbol, sizeof(arm));
    arm(8);
    (void)__typed_alloc_v1_set_strict_free_type_checking(1);
    return 99;
  }
  int strict = strncmp(mode, "strict-", 7) == 0;
  if (strict)
    choose(1);
  struct typed_alloc_descriptor_v1 a = tag(1), b = tag(2);
  if (strstr(mode, "to-untyped")) {
    void *p;
    if (strstr(mode, "malloc")) {
      p = malloc(500);
      assert(p);
    } else if (strstr(mode, "calloc")) {
      p = calloc(1, 500);
      assert(p);
    } else if (strstr(mode, "descriptor"))
      p = typed(&unknown, 500);
    else if (strstr(mode, "large")) {
      p = irralloc_malloc(300001);
      assert(p);
    } else {
      p = irralloc_malloc(500);
      assert(p);
    }
    if (strstr(mode, "zero-digest"))
      memset(a.identity, 0, 32);
    if (strstr(mode, "checked"))
      __typed_alloc_v1_free_checked(&a, p);
    else
      __typed_alloc_v1_free(&a, p);
  } else {
    size_t n = strstr(mode, "large")       ? 300001
               : strstr(mode, "zero-size") ? 0
                                           : 500;
    if (strstr(mode, "zero-digest"))
      memset(a.identity, 0, 32);
    void *p = typed(&a, n);
    if (strstr(mode, "wrong")) {
      if (strstr(mode, "checked"))
        __typed_alloc_v1_free_checked(&b, p);
      else
        __typed_alloc_v1_free(&b, p);
    } else if (strcmp(mode, "strict-c-free") == 0)
      free(p);
    else if (strcmp(mode, "strict-h-free") == 0)
      irralloc_free(p);
    else if (strcmp(mode, "strict-c-sized") == 0)
      free_sized(p, n);
    else if (strcmp(mode, "strict-h-sized") == 0)
      irralloc_free_sized(p, n);
    else if (strcmp(mode, "strict-c-aligned-sized") == 0)
      free_aligned_sized(p, 16, n);
    else if (strcmp(mode, "strict-h-aligned-sized") == 0)
      irralloc_free_aligned_sized(p, 16, n);
    else if (strcmp(mode, "strict-unknown") == 0)
      __typed_alloc_v1_free(&unknown, p);
    else if (strcmp(mode, "strict-checked-zero") == 0)
      __typed_alloc_v1_free_checked(NULL, p);
    else if (strict)
      __typed_alloc_v1_free(NULL, p);
    else
      abort();
  }
  return 99;
}
