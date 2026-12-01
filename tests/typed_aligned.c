#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#ifndef TEST_MAX_SMALL
#define TEST_MAX_SMALL 131072
#endif
#ifndef TEST_CANARY
#define TEST_CANARY 8
#endif
#ifndef TEST_ISOLATION
#define TEST_ISOLATION 1
#endif

static struct typed_alloc_descriptor_v1 type(void) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .identity = {0xa7},
                                        .object_size = 8,
                                        .object_alignment = 8,
                                        .canonical_type =
                                            "typed-aligned-fixture"};
  return d;
}

static void positive(unsigned mask, int isolated) {
  struct typed_alloc_descriptor_v1 d = type();
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  if (isolated)
    assert(__typed_alloc_v1_isolate_type(&d) == 0);
  const size_t sizes[] = {0, 37, 500, TEST_MAX_SMALL - TEST_CANARY, 300001};
  const size_t alignments[] = {1, 8, 16, 64, 4096, 65536};
  for (unsigned known = 0; known < 2; ++known) {
    const struct typed_alloc_descriptor_v1 *descriptor = known ? &d : NULL;
    for (unsigned posix = 0; posix < 2; ++posix) {
      for (size_t ai = posix; ai < sizeof(alignments) / sizeof(alignments[0]);
           ++ai) {
        size_t a = alignments[ai];
        for (size_t si = 0; si < sizeof(sizes) / sizeof(sizes[0]); ++si) {
          /* Keep the bounded isolated region below its one-slot quarantine
           * budget while still crossing several small classes. */
          size_t n = isolated && sizes[si] > 4097 && sizes[si] <= TEST_MAX_SMALL
                         ? 4097
                         : sizes[si];
          errno = EDOM;
          void *p = NULL;
          if (posix)
            assert(__typed_alloc_v1_posix_memalign(descriptor, &p, a, n) == 0);
          else
            p = __typed_alloc_v1_aligned_alloc(descriptor, a, n);
          assert(p && (uintptr_t)p % a == 0 && errno == EDOM);
          struct typed_alloc_descriptor_v1 actual;
          assert(__typed_alloc_v1_describe(p, &actual) == 0);
          assert(actual.flags == (known ? TYPED_ALLOC_KNOWN : 0));
          if (known) {
            assert(memcmp(actual.identity, d.identity, sizeof(d.identity)) ==
                   0);
            assert(actual.object_size == 8 && actual.object_alignment == 8);
          }
          if (n)
            memset(p, 0x6d, n);
          __typed_alloc_v1_refcount_inc(descriptor, p);
          if (a <= 16)
            __typed_alloc_v1_free_sized(descriptor, p, n);
          else
            __typed_alloc_v1_free_aligned_sized(descriptor, p, a, n);
          assert(errno == EDOM);
          assert(__typed_alloc_v1_describe(p, &actual) == 0);
          assert(irralloc_malloc_usable_size(p) >= n);
          for (size_t i = 0; i < n; ++i)
            assert(((unsigned char *)p)[i] == 0x6d);
          __typed_alloc_v1_refcount_dec(descriptor, p);
          assert(errno == EDOM);
        }
      }
    }
  }
  /* No descriptor or geometry is read for NULL deallocation. */
  const struct typed_alloc_descriptor_v1 *invalid = (void *)(uintptr_t)1;
  __typed_alloc_v1_free_sized(invalid, NULL, SIZE_MAX);
  __typed_alloc_v1_free_aligned_sized(invalid, NULL, 0, SIZE_MAX);
  assert(errno == EDOM);
}

static void errors(void) {
  struct typed_alloc_descriptor_v1 d = type();
  const struct typed_alloc_descriptor_v1 *invalid = (void *)(uintptr_t)1;
  void *out = (void *)(uintptr_t)0x1234;
  errno = EDOM;
  assert(__typed_alloc_v1_posix_memalign(invalid, &out, 3, 17) == EINVAL);
  assert(__typed_alloc_v1_posix_memalign(&d, NULL, 16, 17) == EINVAL);
  _Alignas(void *) unsigned char storage[2 * sizeof(void *)];
  assert(__typed_alloc_v1_posix_memalign(&d, (void **)(storage + 1), 16, 17) ==
         EINVAL);
  assert(__typed_alloc_v1_posix_memalign(&d, &out, 4, 17) == EINVAL);
  assert(__typed_alloc_v1_posix_memalign(&d, &out, 16, SIZE_MAX) == ENOMEM);
  assert(out == (void *)(uintptr_t)0x1234 && errno == EDOM);
  assert(!__typed_alloc_v1_aligned_alloc(invalid, 0, 17) && errno == EINVAL);
  assert(!__typed_alloc_v1_aligned_alloc(&d, 3, 17) && errno == EINVAL);
  assert(!__typed_alloc_v1_aligned_alloc(&d, 65536, SIZE_MAX) &&
         errno == ENOMEM);
}

int main(int argc, char **argv) {
  const char *mode = argc > 1 ? argv[1] : "positive";
  unsigned mask =
      argc > 2 ? (unsigned)fixture_number(argv[2], 10, TYPED_ALLOC_CHECK_ALL)
               : 0;
  if (!strcmp(mode, "positive") || !strcmp(mode, "isolated")) {
    positive(mask, !strcmp(mode, "isolated"));
    return 0;
  }
  if (!strcmp(mode, "errors")) {
    errors();
    return 0;
  }
  struct typed_alloc_descriptor_v1 d = type(), wrong = d;
  wrong.identity[31] = 1;
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  size_t limit = !strcmp(mode, "size") || !strcmp(mode, "aligned-size")
                     ? SIZE_MAX - 900000
                     : SIZE_MAX;
  size_t n = argc > 3 ? (size_t)fixture_number(argv[3], 10, limit) : 500;
  int aligned = strstr(mode, "aligned") != NULL;
  void *p = aligned ? __typed_alloc_v1_aligned_alloc(&d, 64, n)
                    : __typed_alloc_v1_malloc(&d, n);
  assert(p);
  if (!strcmp(mode, "wrong-sized"))
    __typed_alloc_v1_free_sized(&wrong, p, n);
  else if (!strcmp(mode, "wrong-aligned"))
    __typed_alloc_v1_free_aligned_sized(&wrong, p, 64, n);
  else if (!strcmp(mode, "size"))
    __typed_alloc_v1_free_sized(&d, p, n + 900000);
  else if (!strcmp(mode, "aligned-size"))
    __typed_alloc_v1_free_aligned_sized(&d, p, 64, n + 900000);
  else if (!strcmp(mode, "aligned-geometry"))
    __typed_alloc_v1_free_aligned_sized(&d, p, 65536, n);
  else if (!strcmp(mode, "unknown-sized"))
    __typed_alloc_v1_free_sized(NULL, p, n);
  else if (!strcmp(mode, "unknown-aligned"))
    __typed_alloc_v1_free_aligned_sized(NULL, p, 64, n);
  else if (!strcmp(mode, "generic-aligned"))
    irralloc_free(p);
  else if (!strcmp(mode, "generic-posix")) {
    __typed_alloc_v1_free(&d, p);
    assert(__typed_alloc_v1_posix_memalign(NULL, &p, 64, n) == 0);
    irralloc_free(p);
  } else {
    assert(!strcmp(mode, "generic-sized"));
    __typed_alloc_v1_free(&d, p);
    p = irralloc_malloc(n);
    __typed_alloc_v1_free_sized(NULL, p, n);
  }
  return 0;
}
