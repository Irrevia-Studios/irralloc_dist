/* Independent behavioral and hardening checks. */
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#ifndef TEST_CANARY
#define TEST_CANARY 8
#endif
#ifndef TEST_MAX_SMALL
#define TEST_MAX_SMALL 131072
#endif
#ifndef TEST_LARGE_OBJECTS
#define TEST_LARGE_OBJECTS 420
#endif
#ifndef TEST_LABEL
#define TEST_LABEL 0
#endif
static struct typed_alloc_descriptor_v1 type(unsigned suffix) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = 1,
                                        .object_size = 8,
                                        .object_alignment = 8,
                                        .canonical_type =
                                            "independent-test-type"};
  d.identity[0] = 0x5a;
  d.identity[31] = (unsigned char)suffix;
  return d;
}
static void check_bytes(const unsigned char *p, size_t n, unsigned char value) {
  for (size_t i = 0; i < n; i++)
    assert(p[i] == value);
}
static void positive(void) {
  /* Include zero-byte requests when checking alignment and free behavior. */
  for (size_t n = 0; n < 256; n++) {
    void *p = irralloc_malloc(n);
    assert(p);
    assert(((uintptr_t)p & 15) == 0);
    assert(irralloc_malloc_usable_size(p) >= n);
    if (n) {
      memset(p, 0x65, n);
      void *q = irralloc_realloc(p, n + 1);
      assert(q);
      check_bytes(q, n, 0x65);
      p = q;
    }
    errno = EDOM;
    irralloc_free(p);
    assert(errno == EDOM);
  }
  /* Shrink and grow across size-class, page and large-allocation boundaries. */
  const size_t boundaries[] = {1023,           1024,
                               1025,           4095,
                               4096,           4097,
                               16384,          TEST_MAX_SMALL - 8,
                               TEST_MAX_SMALL, TEST_MAX_SMALL + 1,
                               180001,         900000};
  for (size_t i = 0; i < sizeof(boundaries) / sizeof(boundaries[0]); i++) {
    size_t n = boundaries[i];
    unsigned char *p = irralloc_calloc(n, 1);
    assert(p);
    check_bytes(p, n, 0);
    memset(p, 0x71, n);
    unsigned char *q = irralloc_realloc(p, n / 2);
    assert(q);
    check_bytes(q, n / 2, 0x71);
    q = irralloc_realloc(q, n * 2 + 37);
    assert(q);
    check_bytes(q, n / 2, 0x71);
    irralloc_free(q);
  }
  for (size_t a = 1; a <= 65536; a *= 2) {
    void *p = irralloc_aligned_alloc(a, 37);
    assert(p && (uintptr_t)p % a == 0);
    memset(p, 19, 37);
    irralloc_free_aligned_sized(p, a, 37);
  }
  /* Invalid alignment must leave the output pointer and errno unchanged. */
  void *untouched = (void *)(uintptr_t)0x1234;
  errno = EDOM;
  assert(irralloc_posix_memalign(&untouched, 3, 8) == EINVAL);
  assert(untouched == (void *)(uintptr_t)0x1234 && errno == EDOM);
  assert(irralloc_posix_memalign(&untouched, 8192, 17) == 0);
  assert((uintptr_t)untouched % 8192 == 0);
  irralloc_free(untouched);
  unsigned char *nonpage = irralloc_aligned_alloc(8192, 4097);
  assert(nonpage);
  memset(nonpage, 0x6a, 4097);
  nonpage = irralloc_realloc(nonpage, TEST_MAX_SMALL + 10000);
  assert(nonpage);
  check_bytes(nonpage, 4097, 0x6a);
  irralloc_free(nonpage);
  /* Origin and usable extent must survive both over-aligned realloc paths. */
  for (size_t grow = 0; grow < 2; grow++) {
    unsigned char *over = irralloc_aligned_alloc(8192, 1);
    assert(over);
    size_t extent = irralloc_malloc_usable_size(over);
    assert(extent == 1);
    memset(over, 0xc7, extent);
    size_t wanted = grow ? TEST_MAX_SMALL + 100000 : 4096;
    unsigned char *moved = irralloc_realloc(over, wanted);
    assert(moved);
    check_bytes(moved, extent, 0xc7);
    irralloc_free(moved);
  }
  assert(!irralloc_malloc(SIZE_MAX));
  assert(errno == ENOMEM);
  assert(!irralloc_calloc(SIZE_MAX, 2));
  /* Failed growth must preserve the allocation and its initialized bytes. */
  unsigned char *old = irralloc_malloc(48);
  assert(old);
  memset(old, 0xac, 48);
  assert(!irralloc_realloc(old, SIZE_MAX));
  check_bytes(old, 48, 0xac);
  assert(!irralloc_reallocarray(old, SIZE_MAX, 2));
  check_bytes(old, 48, 0xac);
  irralloc_free(old);
  void *a = irralloc_malloc(0), *b = irralloc_malloc(0);
  assert(a && b && a != b);
  irralloc_free(a);
  irralloc_free(b);
  old = irralloc_malloc(55);
  assert(old);
  void *zero = irralloc_realloc(old, 0);
  assert(zero && irralloc_malloc_usable_size(zero) == 0);
  irralloc_free(zero);
  old = irralloc_malloc(127);
  assert(old);
  size_t usable = irralloc_malloc_usable_size(old);
  assert(irralloc_malloc_object_size(old + 7) == usable - 7);
  assert(irralloc_malloc_object_size_fast(old) == usable);
  irralloc_free(old);
  int stack = 0;
  assert(irralloc_malloc_object_size(&stack) == SIZE_MAX);
  irralloc_free(NULL);
  __typed_alloc_v1_free_checked((void *)(uintptr_t)1, NULL);
  /* Typed identity must survive a moving resize and match at checked free. */
  struct typed_alloc_descriptor_v1 d = type(1), same = d,
                                   unknown = {.abi_version = 1,
                                              .canonical_type = "unknown"};
  void *p = __typed_alloc_v1_malloc(&d, 24);
  assert(p);
  struct typed_alloc_descriptor_v1 copy;
  assert(__typed_alloc_v1_describe(p, &copy) == 0 &&
         memcmp(copy.identity, d.identity, 32) == 0);
  p = irralloc_realloc(p, 300001);
  assert(p);
  assert(__typed_alloc_v1_describe(p, &copy) == 0 &&
         memcmp(copy.identity, d.identity, 32) == 0);
  __typed_alloc_v1_free_checked(&same, p);
  p = __typed_alloc_v1_malloc(&d, 16);
  __typed_alloc_v1_free(&unknown, p);
  p = __typed_alloc_v1_malloc(&d, 16);
  __typed_alloc_v1_free_checked(NULL, p);
  p = irralloc_malloc(16);
  __typed_alloc_v1_free(&unknown, p);
  p = __typed_alloc_v1_malloc(&d, 16);
  __typed_alloc_v1_free(&same, p);
  p = __typed_alloc_v1_malloc(&d, 16);
  irralloc_free(p);
  assert(__typed_alloc_v1_set_strict_free_type_checking(2) == -1);
  /* Grow/rebuild the large live-object table and then reuse tombstones. */
  void *large[TEST_LARGE_OBJECTS];
  for (size_t i = 0; i < TEST_LARGE_OBJECTS; i++) {
    large[i] = irralloc_malloc(TEST_MAX_SMALL + 8192);
    assert(large[i]);
  }
  for (size_t i = 0; i < TEST_LARGE_OBJECTS; i += 2) {
    irralloc_free(large[i]);
    large[i] = NULL;
  }
  for (size_t i = 0; i < TEST_LARGE_OBJECTS; i += 2) {
    large[i] = irralloc_malloc(TEST_MAX_SMALL + 20000);
    assert(large[i]);
  }
  for (size_t i = 0; i < TEST_LARGE_OBJECTS; i++)
    irralloc_free(large[i]);
  /* Make whole slabs empty repeatedly, exercising cached/protected reuse. */
  for (unsigned round = 0; round < 4; round++) {
    void *slots[120];
    for (size_t i = 0; i < 120; i++) {
      slots[i] = irralloc_malloc(12000);
      assert(slots[i]);
    }
    for (size_t i = 0; i < 120; i++)
      irralloc_free(slots[i]);
    irralloc_malloc_trim(0);
  }
  irralloc_malloc_trim(0);
  if (TEST_LABEL) {
    FILE *maps = fopen("/proc/self/maps", "r");
    assert(maps);
    char line[1024];
    int saw_slabs = 0, saw_metadata = 0;
    while (fgets(line, sizeof(line), maps)) {
      saw_slabs |= strstr(line, "irralloc slabs") != NULL;
      saw_metadata |= strstr(line, "irralloc metadata") != NULL;
    }
    fclose(maps);
    assert(saw_slabs && saw_metadata);
  }
}
static void *worker(void *arg) {
  unsigned id = (unsigned)(uintptr_t)arg;
  uint64_t random = id + 17;
  void *live[32] = {0};
  size_t lengths[32] = {0};
  for (unsigned step = 0; step < 3000; step++) {
    random = random * 6364136223846793005ULL + 1;
    size_t at = (random >> 32) % 32;
    if (live[at]) {
      check_bytes(live[at], lengths[at], (unsigned char)(id + 1));
      irralloc_free(live[at]);
      live[at] = NULL;
    }
    size_t n = (random >> 16) % 7000 + 1;
    live[at] = irralloc_malloc(n);
    assert(live[at]);
    lengths[at] = n;
    memset(live[at], (int)(id + 1), n);
  }
  for (size_t i = 0; i < 32; i++)
    if (live[i]) {
      check_bytes(live[i], lengths[i], (unsigned char)(id + 1));
      irralloc_free(live[i]);
    }
  return NULL;
}
static void threads(void) {
  pthread_t t[6];
  for (unsigned i = 0; i < 6; i++)
    assert(pthread_create(&t[i], NULL, worker, (void *)(uintptr_t)i) == 0);
  /* Fork while allocator activity is ongoing; child reseeding/locks must work.
   */
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    void *p = irralloc_malloc(444);
    if (!p)
      _exit(3);
    irralloc_free(p);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
         WEXITSTATUS(status) == 0);
  for (unsigned i = 0; i < 6; i++)
    assert(pthread_join(t[i], NULL) == 0);
}
static void negative(const char *name) {
  struct typed_alloc_descriptor_v1 a = type(1), b = type(2),
                                   unknown = {.abi_version = 1,
                                              .canonical_type = "unknown"};
  if (strcmp(name, "write-after-free") == 0) {
    /* The 5120-byte class has eight slots and cannot be guarded-sampled.
     * With slot quarantine disabled, keeping seven slots live makes the
     * remaining slot the only possible reuse. */
    unsigned char *slots[8];
    for (size_t i = 0; i < 8; ++i) {
      slots[i] = __typed_alloc_v1_malloc(&a, 5000);
      assert(slots[i]);
    }
    irralloc_free(slots[0]);
    *(volatile unsigned char *)slots[0] = 1;
    (void)__typed_alloc_v1_malloc(&a, 5000);
    _exit(99);
  }
  unsigned char *p = __typed_alloc_v1_malloc(&a, 16);
  assert(p);
  if (strcmp(name, "interior-realloc") == 0) {
    (void)irralloc_realloc(p + 1, 16);
  } else if (strcmp(name, "freed-realloc") == 0) {
    irralloc_free(p);
    (void)irralloc_realloc(p, 16);
  } else if (strcmp(name, "canary-realloc") == 0) {
    p[32 - TEST_CANARY] ^= 1;
    (void)irralloc_realloc(p, 16);
  } else if (strcmp(name, "type-mismatch") == 0) {
    __typed_alloc_v1_free(&b, p);
  } else if (strcmp(name, "strict-default-mismatch") == 0) {
    assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
    __typed_alloc_v1_free_checked(&unknown, p);
  } else if (strcmp(name, "strict-switch") == 0) {
    assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
    __typed_alloc_v1_free(&b, p);
  } else if (strcmp(name, "sized-mismatch") == 0) {
    irralloc_free_sized(p, 256);
  } else if (strcmp(name, "zero-sized-mismatch") == 0) {
    p = irralloc_malloc(0);
    irralloc_free_sized(p, SIZE_MAX);
  } else if (strcmp(name, "double-free") == 0) {
    irralloc_free(p);
    irralloc_free(p);
  } else if (strcmp(name, "large-uaf") == 0) {
    p = irralloc_malloc(TEST_MAX_SMALL + 4096);
    assert(p);
    irralloc_free(p);
    *(volatile unsigned char *)p = 1;
  } else if (strcmp(name, "zero-access") == 0) {
    p = irralloc_malloc(0);
    *(volatile unsigned char *)p = 1;
  } else if (strcmp(name, "zero-alignment") == 0) {
    assert(!irralloc_aligned_alloc(0, 10));
    exit(0);
  } else {
    abort();
  }
  _exit(99);
}
int main(int argc, char **argv) {
  if (argc > 1 && strcmp(argv[1], "threads") == 0) {
    threads();
    return 0;
  }
  if (argc > 1) {
    negative(argv[1]);
    return 99;
  }
  positive();
  return 0;
}
