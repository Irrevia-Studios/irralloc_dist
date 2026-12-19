#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <string.h>

static void resize_tail(const struct typed_alloc_descriptor_v1 *d) {
  unsigned char *p = __typed_alloc_v1_malloc(d, 40);
  assert(p && __typed_alloc_v1_malloc_usable_size(d, p) == 40);
  memset(p, 0x5a, 40);
  __typed_alloc_v1_refcount_inc(d, p + 39);
  unsigned char *q = __typed_alloc_v1_realloc(d, p, 33);
  assert(q == p && __typed_alloc_v1_malloc_usable_size(d, q) == 33);
  assert(__typed_alloc_v1_malloc_object_size(d, q + 33) == 0);
  assert(p[39] == 0x5a);
  p[39] = 0x63;
  __typed_alloc_v1_refcount_inc(d, p + 39);
  __typed_alloc_v1_refcount_dec(d, p + 39);
  __typed_alloc_v1_refcount_dec(d, p + 39);
  q = __typed_alloc_v1_realloc(d, p, 40);
  assert(q == p);
  for (size_t i = 0; i < 40; ++i)
    assert(q[i] == (i < 33 ? 0x5a : 0));
  q = __typed_alloc_v1_realloc(d, q, 33);
  assert(q == p);
  errno = EDOM;
  assert(__typed_alloc_v1_realloc(d, q, SIZE_MAX) == NULL && errno == ENOMEM);
  assert(__typed_alloc_v1_malloc_usable_size(d, q) == 33 && q[32] == 0x5a);
  __typed_alloc_v1_free(d, q);
}

static void resize_large_tail(void) {
  const size_t original = 262161, smaller = 262145;
  unsigned char *p = irralloc_malloc(original);
  assert(p && irralloc_malloc_usable_size(p) == original);
  memset(p, 0x37, original);
  irralloc_refcount_inc(p + original - 1);
  unsigned char *q = irralloc_realloc(p, smaller);
  assert(q == p && irralloc_malloc_usable_size(p) == smaller);
  assert(p[original - 1] == 0x37);
  irralloc_refcount_dec(p + original - 1);
  q = irralloc_realloc(p, original);
  assert(q == p);
  for (size_t i = 0; i < original; ++i)
    assert(q[i] == (i < smaller ? 0x37 : 0));
  irralloc_free(q);
}

static void move_large_with_retained_tail(void) {
  const size_t original = 262161, smaller = 262145, larger = 524288;
  unsigned char *p = irralloc_malloc(original);
  assert(p);
  memset(p, 0x37, original);
  unsigned char *tail = p + smaller;
  irralloc_refcount_inc(tail);
  unsigned char *q = irralloc_realloc(p, smaller);
  assert(q == p && irralloc_malloc_usable_size(q) == smaller);

  unsigned char *replacement = irralloc_realloc(q, larger);
  assert(replacement && replacement != p);
  assert(irralloc_malloc_usable_size(replacement) == larger);
  for (size_t i = 0; i < smaller; ++i)
    assert(replacement[i] == 0x37);
  for (size_t i = smaller; i < original; ++i) {
    assert(replacement[i] == 0);
    assert(tail[i - smaller] == 0x37);
  }
  irralloc_refcount_dec(tail);
  irralloc_free(replacement);
}

static void compiler_retained_tail(void) {
  assert(irralloc_set_compiler_managed(1) == 0);
  const size_t sizes[] = {40, 500, 262161};
  for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); ++i) {
    size_t n = sizes[i];
    unsigned char *p = irralloc_malloc(n);
    assert(p);
    p[n - 1] = 0x73;
    irralloc_refcount_inc(p + n - 1);
    irralloc_refcount_inc(p + n - 1);
    unsigned char *q = irralloc_realloc(p, n - 1);
    assert(q == p && irralloc_malloc_usable_size(q) == n - 1);
    irralloc_free(q);
    irralloc_refcount_dec(p + n - 1);
    assert(p[n - 1] == 0x73);
    irralloc_refcount_inc(p + n - 1);
    irralloc_refcount_dec(p + n - 1);
    assert(p[n - 1] == 0x73);
    irralloc_refcount_dec(p + n - 1);
  }
}

static void claimed_padding(void) {
  struct typed_alloc_descriptor_v1 d = {
      .abi_version = 1, .flags = TYPED_ALLOC_KNOWN, .identity = {0x39, 0xd1}};
  assert(__typed_alloc_v1_register_access_assurances(
             &d, TYPED_ALLOC_ACCESS_ALL) == 0);
  /* The bounds claim skips padding scans. Newly exposed bytes still have to
   * be zero after allocation/shrink, including allocations whose WAF scan is
   * sampled away. No counted-reference operation is valid for this record. */
  for (unsigned i = 0; i < 256; ++i) {
    unsigned char *p = __typed_alloc_v1_malloc(&d, 33);
    assert(p);
    memset(p, 0x67, 33);
    unsigned char *q = __typed_alloc_v1_realloc(&d, p, 40);
    assert(q == p);
    for (size_t at = 33; at < 40; ++at)
      assert(q[at] == 0);
    memset(q, 0x79, 40);
    assert(__typed_alloc_v1_realloc(&d, q, 33) == q);
    assert(__typed_alloc_v1_realloc(&d, q, 40) == q);
    for (size_t at = 33; at < 40; ++at)
      assert(q[at] == 0);
    __typed_alloc_v1_free(&d, q);
  }
}

int main(int argc, char **argv) {
  if (argc == 2 && strcmp(argv[1], "compiler") == 0) {
    compiler_retained_tail();
    return 0;
  }
  assert(argc == 1 || (argc == 2 && strcmp(argv[1], "in-place") == 0));
  claimed_padding();
  struct typed_alloc_descriptor_v1 d = {
      .abi_version = 1, .flags = TYPED_ALLOC_KNOWN, .identity = {0x38, 0xd1}};
  resize_tail(&d);
  resize_large_tail();
  if (argc == 1)
    move_large_with_retained_tail();
  d.identity[31]++;
  assert(__typed_alloc_v1_isolate_type(&d) == 0);
  resize_tail(&d);
  const size_t sizes[] = {0, 1, 16, 33, 40, 500, 4095, 131064, 131073, 300001};
  const size_t alignments[] = {16, 32, 4096, 8192};
  for (size_t a = 0; a < sizeof(alignments) / sizeof(*alignments); ++a) {
    for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); ++i) {
      size_t n = sizes[i];
      unsigned char *p = irralloc_aligned_alloc(alignments[a], n);
      assert(p && irralloc_malloc_usable_size(p) == n);
      if (n) {
        p[0] = 0x21;
        p[n - 1] = 0x42;
      }
      irralloc_free_aligned_sized(p, alignments[a], n);
    }
  }
  return 0;
}
