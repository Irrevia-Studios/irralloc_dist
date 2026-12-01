#define _GNU_SOURCE
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
// Only the test archive supplies these hypothetical entry points. The
// canonical descriptor format is still v1, independent of entry API version.
void *irralloc_fixture_v2_malloc(const struct typed_alloc_descriptor_v1 *,
                                 size_t);
void irralloc_fixture_v2_free(const struct typed_alloc_descriptor_v1 *, void *);
void *irralloc_fixture_v2_realloc(const struct typed_alloc_descriptor_v1 *,
                                  void *, size_t);
void *irralloc_fixture_v2_reallocarray(const struct typed_alloc_descriptor_v1 *,
                                       void *, size_t, size_t);
void *irralloc_fixture_v2_calloc(const struct typed_alloc_descriptor_v1 *,
                                 size_t, size_t);
static const struct typed_alloc_descriptor_v1 known = {
    .abi_version = 1,
    .flags = TYPED_ALLOC_KNOWN,
    .identity = {0x53},
    .object_size = 4,
    .object_alignment = 4,
    .canonical_type = "version-int"};
static const struct typed_alloc_descriptor_v1 unknown = {.abi_version = 1};
static void *allocate(unsigned version,
                      const struct typed_alloc_descriptor_v1 *d, size_t size) {
  return version == 1 ? __typed_alloc_v1_malloc(d, size)
                      : irralloc_fixture_v2_malloc(d, size);
}
static void *allocate_zero(unsigned version,
                           const struct typed_alloc_descriptor_v1 *d,
                           size_t n) {
  return version == 1 ? __typed_alloc_v1_calloc(d, 1, n)
                      : irralloc_fixture_v2_calloc(d, 1, n);
}
static void release(unsigned version, const struct typed_alloc_descriptor_v1 *d,
                    void *p) {
  if (version == 1)
    __typed_alloc_v1_free(d, p);
  else
    irralloc_fixture_v2_free(d, p);
}
static void *resize(unsigned version, const struct typed_alloc_descriptor_v1 *d,
                    void *p, size_t size) {
  return version == 1 ? __typed_alloc_v1_realloc(d, p, size)
                      : irralloc_fixture_v2_realloc(d, p, size);
}
static void recorded(unsigned version, void *p,
                     const struct typed_alloc_descriptor_v1 *d) {
  const int covered = version == 1 && d == &known;
  struct typed_alloc_descriptor_v1 actual;
  assert((covered ? __typed_alloc_v1_describe_checked(d, p, &actual)
                  : __typed_alloc_v1_describe(p, &actual)) == 0);
  assert(actual.flags == (d ? d->flags : 0));
  assert(memcmp(actual.identity, d ? d->identity : (unsigned char[32]){0},
                32) == 0);
  char text[32];
  const char *expected =
      d && (d->flags & TYPED_ALLOC_KNOWN) ? "version-int" : "unknown";
  assert((covered ? __typed_alloc_v1_canonical_type_checked(d, p, text,
                                                            sizeof(text))
                  : __typed_alloc_v1_canonical_type(p, text, sizeof(text))) ==
         strlen(expected) + 1);
  assert(strcmp(text, expected) == 0);
}
static void positive(unsigned mask) {
  assert(__typed_alloc_v1_register_access_assurances(
             &known, TYPED_ALLOC_ACCESS_ALL) == 0);
  const size_t sizes[] = {0,      4,   5, 500,        501,        300001,
                          300009, 500, 0, 40UL << 20, 65UL << 20, 1};
  for (unsigned version = 1; version <= 2; ++version) {
    for (unsigned typed = 0; typed <= 2; ++typed) {
      const struct typed_alloc_descriptor_v1 *d = typed == 0   ? NULL
                                                  : typed == 1 ? &unknown
                                                               : &known;
      void *p = allocate(version, d, 4);
      assert(p);
      for (size_t i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        errno = EDOM;
        p = resize(version, d, p, sizes[i]);
        assert(p && errno == EDOM);
        recorded(version, p, d);
        assert((version == 1 && typed == 2
                    ? __typed_alloc_v1_access_assurances_checked(d, p)
                    : __typed_alloc_v1_access_assurances(p)) ==
               (version == 1 && typed == 2 ? TYPED_ALLOC_ACCESS_ALL : 0));
      }
      release(version, d, p);
      if (!(mask & TYPED_ALLOC_CHECK_REALLOC) &&
          !(version == 1 && typed == 2)) {
        p = allocate(version, d, 4);
        assert(p);
        memset(p, 0x6a, 4);
        p = realloc(p, 500);
        assert(p && ((unsigned char *)p)[3] == 0x6a);
        p = reallocarray(p, 1, 300001);
        assert(p && ((unsigned char *)p)[3] == 0x6a);
        recorded(version, p, d);
        release(version, d, p);
      }
      if (!(mask & TYPED_ALLOC_CHECK_FREE) && !(version == 1 && typed == 2)) {
        p = allocate(version, d, 4);
        assert(p);
        free(p);
      }
    }
  }
  // Both API versions can coexist, including identical type identities.
  void *a = allocate(1, &known, 4), *b = allocate(2, &known, 4);
  assert(a && b);
  release(2, &known, b);
  release(1, &known, a);
}
int main(int argc, char **argv) {
  assert(argc >= 3);
  unsigned mask = (unsigned)fixture_number(argv[1], 10, TYPED_ALLOC_CHECK_ALL);
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  const char *mode = argv[2];
  if (strcmp(mode, "positive") == 0) {
    positive(mask);
    return 0;
  }
  assert(argc == 5);
  unsigned version = (unsigned)fixture_number(argv[3], 10, 2);
  assert(version >= 1);
  const struct typed_alloc_descriptor_v1 *d =
      fixture_number(argv[4], 10, 1) ? &known : NULL;
  size_t size = strstr(mode, "large")       ? 300001
                : strcmp(mode, "zero") == 0 ? 0
                                            : 500;
  if (strcmp(mode, "remap") == 0)
    size = 40UL << 20;
  void *p = strstr(mode, "calloc") ? allocate_zero(version, d, size)
                                   : allocate(version, d, size);
  assert(p);
  if (strstr(mode, "generic-") != NULL) {
    assert(!(mask & TYPED_ALLOC_CHECK_REALLOC));
    p = realloc(p, 300001);
    assert(p);
    p = reallocarray(p, 1, 700);
    assert(p);
  }
  if (strcmp(mode, "sized-free") == 0)
    __typed_alloc_v1_free_sized(d, p, size);
  else if (strcmp(mode, "aligned-sized-free") == 0)
    __typed_alloc_v1_free_aligned_sized(d, p, 16, size);
  else if (strcmp(mode, "strict-free") == 0)
    free(p);
  else if (strcmp(mode, "strict-realloc") == 0)
    (void)realloc(p, 501);
  else if (strstr(mode, "free"))
    release(3 - version, d, p);
  else if (strcmp(mode, "array") == 0) {
    if (version == 1)
      (void)irralloc_fixture_v2_reallocarray(d, p, SIZE_MAX, 2);
    else
      (void)__typed_alloc_v1_reallocarray(d, p, SIZE_MAX, 2);
  } else {
    size_t wanted = strcmp(mode, "same") == 0    ? 501
                    : strcmp(mode, "huge") == 0  ? SIZE_MAX
                    : strcmp(mode, "zero") == 0  ? 0
                    : strcmp(mode, "remap") == 0 ? 65UL << 20
                    : strcmp(mode, "large") == 0 ? 300009
                                                 : 700;
    (void)resize(3 - version, d, p, wanted);
  }
  return 99;
}
