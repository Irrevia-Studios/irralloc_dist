#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
static const struct typed_alloc_descriptor_v1 unknown = {.abi_version = 1};
static struct typed_alloc_descriptor_v1 descriptor(void) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .identity = {0x44},
                                        .object_size = 4,
                                        .object_alignment = 4,
                                        .canonical_type = "calloc-int"};
  return d;
}
static void recorded(void *p, const struct typed_alloc_descriptor_v1 *d) {
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(actual.flags == (d ? d->flags : 0));
  assert(memcmp(actual.identity, d ? d->identity : (unsigned char[32]){0},
                32) == 0);
  char text[32];
  const char *expected =
      d && (d->flags & TYPED_ALLOC_KNOWN) ? "calloc-int" : "unknown";
  assert(__typed_alloc_v1_canonical_type(p, text, sizeof(text)) ==
         strlen(expected) + 1);
  assert(strcmp(text, expected) == 0);
}
static void positive(unsigned mask) {
  struct typed_alloc_descriptor_v1 d = descriptor();
  const size_t products[][2] = {{0, 0},   {0, SIZE_MAX}, {SIZE_MAX, 0},
                                {1, 1},   {4, 1},        {31, 4},
                                {3, 171}, {3, 100001},   {5, 6}};
  for (unsigned kind = 0; kind < 3; ++kind) {
    const struct typed_alloc_descriptor_v1 *tag = kind == 0   ? NULL
                                                  : kind == 1 ? &unknown
                                                              : &d;
    for (unsigned round = 0; round < 3; ++round) {
      for (size_t i = 0; i < sizeof(products) / sizeof(products[0]); ++i) {
        size_t n = products[i][0] * products[i][1];
        errno = ERANGE;
        unsigned char *p =
            __typed_alloc_v1_calloc(tag, products[i][0], products[i][1]);
        assert(p && errno == ERANGE);
        recorded(p, tag);
        for (size_t at = 0; at < n; ++at)
          assert(p[at] == 0);
        if (n)
          memset(p, 0x7c, n);
        p = __typed_alloc_v1_realloc(tag, p, n + 17);
        assert(p && errno == ERANGE);
        recorded(p, tag);
        for (size_t at = 0; at < n; ++at)
          assert(p[at] == 0x7c);
        __typed_alloc_v1_free(tag, p);
        if (!(mask & TYPED_ALLOC_CHECK_FREE)) {
          p = __typed_alloc_v1_calloc(tag, 1, 4);
          assert(p && p[0] == 0 && p[3] == 0);
          free(p);
        }
      }
    }
    errno = 0;
    assert(!__typed_alloc_v1_calloc(tag, SIZE_MAX, 2) && errno == ENOMEM);
    errno = 0;
    assert(!__typed_alloc_v1_calloc(tag, 1, (size_t)PTRDIFF_MAX + 1) &&
           errno == ENOMEM);
  }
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
  struct typed_alloc_descriptor_v1 d = descriptor();
  if (strcmp(mode, "bad-abi") == 0)
    d.abi_version = 2;
  else if (strcmp(mode, "bad-flags") == 0)
    d.flags = 8;
  else if (strcmp(mode, "bad-alignment") == 0)
    d.object_alignment = 3;
  else if (strcmp(mode, "bad-unknown") == 0)
    d.flags = 0;
  else if (strcmp(mode, "conflict") == 0) {
    void *first = __typed_alloc_v1_malloc(&d, 4);
    assert(first);
    d.object_size = 5;
  } else if (strcmp(mode, "wrong-free") == 0) {
    void *p = __typed_alloc_v1_calloc(&d, 1, 4);
    assert(p);
    d.identity[0] ^= 1;
    __typed_alloc_v1_free(&d, p);
    return 99;
  } else if (strcmp(mode, "strict-unknown") == 0) {
    void *p = __typed_alloc_v1_calloc(&unknown, 1, 4);
    assert(p);
    free(p);
    return 99;
  }
  (void)__typed_alloc_v1_calloc(&d, 2, 16);
  return 99;
}
