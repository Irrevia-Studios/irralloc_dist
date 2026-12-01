#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <string.h>
struct object {
  unsigned char *p;
  size_t n;
  unsigned char value;
};
static uint64_t state = 0x93452829;
static uint64_t random_word(void) {
  state ^= state << 13;
  state ^= state >> 7;
  state ^= state << 17;
  return state;
}
static void check(struct object *o) {
  for (size_t i = 0; i < o->n; i++)
    assert(o->p[i] == o->value);
}
int main(void) {
  struct object live[32] = {0};
  const size_t boundaries[] = {
      0,    1,     8,     15,    16,     17,     24,     31,    32,
      33,   40,    48,    56,    120,    127,    128,    4095,  4096,
      4097, 16376, 16384, 16385, 131064, 131072, 131073, 200001};
  unsigned exhausted = 0;
  for (unsigned step = 0; step < 10000; step++) {
    struct object *o = &live[random_word() % 32];
    if (o->p)
      check(o);
    size_t n = boundaries[random_word() %
                          (sizeof(boundaries) / sizeof(boundaries[0]))];
    if (o->p && random_word() % 3 == 0) {
      unsigned char *q = irralloc_realloc(o->p, n);
      if (!q) {
        assert(errno == ENOMEM);
        check(o); /* A recoverable failure preserves the live allocation. */
        exhausted++;
        continue;
      }
      size_t keep = o->n < n ? o->n : n;
      for (size_t i = 0; i < keep; i++)
        assert(q[i] == o->value);
      o->p = q;
      o->n = n;
    } else {
      if (o->p)
        irralloc_free(o->p);
      size_t alignment = 1UL << (random_word() % 17);
      o->p = irralloc_aligned_alloc(alignment, n);
      if (!o->p) {
        assert(errno == ENOMEM);
        o->n = 0;
        exhausted++;
        continue;
      }
      assert((uintptr_t)o->p % alignment == 0);
      o->n = n;
    }
    o->value = (unsigned char)random_word();
    if (o->n)
      memset(o->p, o->value, o->n);
  }
  for (size_t i = 0; i < 32; i++)
    if (live[i].p) {
      check(&live[i]);
      irralloc_free(live[i].p);
    }
  printf("10000 allocation operations; %u recoverable ENOMEM results\n",
         exhausted);
  return 0;
}
