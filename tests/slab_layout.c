#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum { BLOCKS = 16, SLOTS = 64, SLAB_BYTES = 32768, WINDOW = 8 };
static struct typed_alloc_descriptor_v1 descriptor = {
    .abi_version = 1,
    .flags = 1,
    .identity = {0x92, 0x3a},
    .object_size = 500,
    .object_alignment = 8,
    .canonical_type = "slab-selection-fixture"};
static unsigned char *objects[BLOCKS][SLOTS];
static uintptr_t bases[BLOCKS];
static unsigned expected[BLOCKS], remaining;
static int selected_nonhead;

static unsigned group(void *p) {
  uintptr_t address = (uintptr_t)p;
  for (unsigned i = 0; i < BLOCKS; i++)
    if (address >= bases[i] && address - bases[i] < SLAB_BYTES)
      return i;
  abort();
}
static void selected(unsigned id) {
  unsigned at = 0;
  while (at < remaining && expected[at] != id)
    at++;
  assert(at < remaining && at < WINDOW);
  selected_nonhead |= at != 0;
  memmove(expected + at, expected + at + 1,
          (remaining - at - 1) * sizeof(*expected));
  remaining--;
}
static void initialize(void) {
  assert(__typed_alloc_v1_isolate_type(&descriptor) == 0);
  for (unsigned i = 0; i < BLOCKS; i++) {
    bases[i] = UINTPTR_MAX;
    for (unsigned j = 0; j < SLOTS; j++) {
      unsigned char *p = __typed_alloc_v1_malloc(&descriptor, 500);
      assert(p && irralloc_malloc_usable_size(p) == 500);
      objects[i][j] = p;
      if ((uintptr_t)p < bases[i])
        bases[i] = (uintptr_t)p;
    }
    for (unsigned j = 0; j < SLOTS; j++)
      assert((uintptr_t)objects[i][j] - bases[i] < SLAB_BYTES);
    for (unsigned k = 0; k < i; k++)
      assert(bases[i] > bases[k] && bases[i] - bases[k] >= SLAB_BYTES);
  }
}
static void free_block(unsigned at) {
  for (unsigned j = 0; j < SLOTS; j++)
    __typed_alloc_v1_free(&descriptor, objects[at][j]);
}
static unsigned fill_block(unsigned at) {
  unsigned id = BLOCKS;
  for (unsigned j = 0; j < SLOTS; j++) {
    unsigned char *p = __typed_alloc_v1_malloc(&descriptor, 500);
    assert(p);
    objects[at][j] = p;
    if (j == 0) {
      id = group(p);
      selected(id);
    }
    assert(group(p) == id);
    for (unsigned k = 0; k < j; k++)
      assert(objects[at][k] != p);
  }
  return id;
}
static void guards(void) {
  void *held[128];
  unsigned run = 0, previous_run = 0, varied = 0, gaps = 0;
  for (unsigned i = 0; i < 128; i++) {
    held[i] = irralloc_malloc(131064);
    assert(held[i]);
    if (i) {
      uintptr_t distance = (uintptr_t)held[i] - (uintptr_t)held[i - 1];
      assert(distance == 131072 || distance == 262144);
      if (distance == 262144) {
        assert(run >= 1 && run <= 4);
        if (previous_run)
          varied |= run != previous_run;
        previous_run = run;
        run = 0;
        gaps++;
      }
    }
    run++;
    assert(run <= 4);
  }
  assert(gaps >= 31 && varied);
  for (unsigned i = 0; i < 128; i++)
    irralloc_free(held[i]);
}
static void partial(void) {
  initialize();
  /* Repeatedly cross full/partial boundaries in different insertion orders.
     Selection must stay within the live window as its length shrinks to zero.
   */
  for (unsigned round = 0; round < 32; round++) {
    for (unsigned i = 0; i < BLOCKS; i++) {
      unsigned id = (i + round) % BLOCKS;
      __typed_alloc_v1_free(&descriptor, objects[id][0]);
      expected[BLOCKS - 1 - i] = id;
    }
    remaining = BLOCKS;
    for (unsigned i = 0; i < BLOCKS; i++) {
      unsigned char *p = __typed_alloc_v1_malloc(&descriptor, 500);
      assert(p);
      unsigned id = group(p);
      assert(p == objects[id][0]);
      selected(id);
      objects[id][0] = p;
    }
    assert(remaining == 0);
  }
  assert(selected_nonhead);
  for (unsigned i = 0; i < BLOCKS; i++)
    free_block(i);
}
static void unused(int protected) {
  initialize();
  for (unsigned i = 0; i < BLOCKS; i++)
    free_block(i);
  remaining = 4;
  for (unsigned i = 0; i < 4; i++)
    expected[i] = 3 - i;
  for (unsigned round = 0; round < (protected ? 1U : 8U); round++) {
    unsigned ids[4];
    for (unsigned i = 0; i < 4; i++)
      ids[i] = fill_block(i);
    assert(remaining == 0);
    if (!protected && round != 7) {
      for (unsigned i = 0; i < 4; i++) {
        free_block(i);
        expected[3 - i] = ids[i];
      }
      remaining = 4;
    }
  }
  if (protected) {
    selected_nonhead = 0;
    remaining = 12;
    for (unsigned i = 0; i < 12; i++)
      expected[i] = i + 4;
    for (unsigned i = 4; i < BLOCKS; i++)
      fill_block(i);
    assert(remaining == 0);
  }
  assert(selected_nonhead);
  for (unsigned i = 0; i < (protected ? BLOCKS : 4); i++)
    free_block(i);
}
int main(int argc, char **argv) {
  assert(argc == 2);
  if (strcmp(argv[1], "guards") == 0)
    guards();
  else if (strcmp(argv[1], "partial") == 0)
    partial();
  else if (strcmp(argv[1], "cached") == 0)
    unused(0);
  else {
    assert(strcmp(argv[1], "protected") == 0);
    unused(1);
  }
  return 0;
}
