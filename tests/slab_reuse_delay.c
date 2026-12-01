#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>

#ifndef TEST_EXPECT_ZERO
#define TEST_EXPECT_ZERO 0
#endif

enum { ITERATIONS = 1024, DELAY = 16, MAX_SLABS = DELAY / 2 + 1 };
static uintptr_t slabs[ITERATIONS];
static unsigned last_free[ITERATIONS];

int main(void) {
  struct typed_alloc_descriptor_v1 descriptor = {.abi_version = 1,
                                                 .flags = TYPED_ALLOC_KNOWN,
                                                 .identity = {0xd9, 0x64},
                                                 .canonical_type =
                                                     "delayed-slab-reuse"};
  assert(__typed_alloc_v1_isolate_type(&descriptor) == 0);
  unsigned count = 0;
  for (unsigned operation = 0; operation < ITERATIONS; operation++) {
    unsigned char *p = __typed_alloc_v1_malloc(&descriptor, 16);
    assert(p);
#if TEST_EXPECT_ZERO
    for (unsigned byte = 0; byte < 16; byte++)
      assert(p[byte] == 0);
#endif
    p[0] = 42;
    /* This class has a single 4096-byte slab page, with or without canaries. */
    uintptr_t base = (uintptr_t)p & ~(uintptr_t)4095;
    unsigned id = 0;
    while (id < count && slabs[id] != base)
      id++;
    if (id == count) {
      assert(count < MAX_SLABS);
      slabs[count++] = base;
    } else {
      /* Allocation and reclamation each advance the private class epoch.
       * last_free records the number of completed allocation/free pairs.
       */
      unsigned gap = operation - last_free[id];
      assert(2 * gap + 1 >= DELAY);
    }
    __typed_alloc_v1_free(&descriptor, p);
    last_free[id] = operation + 1;
  }
  assert(count == MAX_SLABS);
  puts("delayed reuse preserves age without stranding cached slabs");
}
