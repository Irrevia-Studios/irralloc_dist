#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static uint64_t canary(unsigned char *p) {
  uint64_t value;
  memcpy(&value, p + 504, sizeof(value));
  return value;
}
int main(int argc, char **argv) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN};
  d.identity[0] = 0xa7;
  const int trusted = argc > 1 && strncmp(argv[1], "trusted", 7) == 0;
  if (trusted)
    assert(__typed_alloc_v1_register_access_assurances(
               &d, TYPED_ALLOC_ACCESS_ALL) == 0);
  assert(__typed_alloc_v1_isolate_type(&d) == 0);
  unsigned char *anchor = __typed_alloc_v1_malloc(&d, 500);
  unsigned char *p = __typed_alloc_v1_malloc(&d, 500);
  assert(anchor && p && __typed_alloc_v1_malloc_usable_size(&d, p) == 500);
  uint64_t active = canary(p);
  assert((active & 255) == 0 && active != canary(anchor));
  if (!trusted)
    irralloc_refcount_inc(p);
  __typed_alloc_v1_free(&d, p);
  if (!trusted) {
    assert(canary(p) ==
           active); /* Held references still have active contents. */
    irralloc_refcount_dec(p);
  }
  uint64_t inactive =
      canary(p); /* Deliberate post-free observation in fixture. */
  assert((inactive & 255) == 0 && inactive != active);
  if (argc > 1 && (strcmp(argv[1], "corrupt") == 0 ||
                   strcmp(argv[1], "trusted-corrupt") == 0)) {
    /* Run only without quarantine: the first slab must select this unused slot
     * within 63 allocations, without relying on random eviction probabilities.
     */
    memcpy(p + 504, &active, sizeof(active));
    for (unsigned i = 0; i < 64; ++i)
      assert(__typed_alloc_v1_malloc(&d, 500));
    abort();
  }
  __typed_alloc_v1_free(&d, anchor);
  return 0;
}
