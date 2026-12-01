/* Deliberate canary corruption tests, including neighbors whose payload pages
 * become inaccessible. Run with sampling disabled so slot adjacency is exact.
 */
#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static void corrupt(unsigned char *p, size_t size) {
  uint64_t tag;
  memcpy(&tag, p + size - 8, sizeof(tag));
  tag ^= UINT64_C(1) << 63;
  memcpy(p + size - 8, &tag, sizeof(tag));
}
int main(int argc, char **argv) {
  assert(argc == 2);
  const char *mode = argv[1];
  const int trusted = strncmp(mode, "trusted-", 8) == 0;
  if (trusted)
    mode += 8;
  int private = strncmp(mode, "private-", 8) == 0;
  if (private)
    mode += 8;
  const int force_privileged = strncmp(mode, "privileged-", 11) == 0;
  if (force_privileged)
    mode += 11;
  const int cleared = strcmp(mode, "cleared") == 0;
  const int privileged = force_privileged || strcmp(mode, "privileged") == 0;
  if (cleared)
    assert(irralloc_set_zero_on_retire(1) == 0);
  if (privileged)
    assert(irralloc_enable_privileged(1) == 0);
  const size_t size = cleared || strcmp(mode, "privileged") == 0 ? 4096 : 512;
  const unsigned slots = size == 512 ? 64 : 8;
  struct typed_alloc_descriptor_v1 d = {
      .abi_version = 1, .flags = TYPED_ALLOC_KNOWN, .identity = {0xce, 0x81}};
  if (trusted)
    assert(__typed_alloc_v1_register_access_assurances(
               &d, TYPED_ALLOC_ACCESS_ALL) == 0);
  if (private)
    assert(__typed_alloc_v1_isolate_type(&d) == 0);
  unsigned char *p[64] = {0}, *ordered[64] = {0};
  uintptr_t first = UINTPTR_MAX;
  for (unsigned i = 0; i < slots; i++) {
    p[i] = __typed_alloc_v1_malloc(&d, size - TEST_CANARY);
    assert(p[i] &&
           __typed_alloc_v1_malloc_usable_size(&d, p[i]) == size - TEST_CANARY);
    if ((uintptr_t)p[i] < first)
      first = (uintptr_t)p[i];
  }
  for (unsigned i = 0; i < slots; i++) {
    uintptr_t offset = (uintptr_t)p[i] - first;
    assert(offset < slots * size && offset % size == 0);
    unsigned at = (unsigned)(offset / size);
    assert(!ordered[at]);
    ordered[at] = p[i];
  }
  const unsigned middle = slots / 2;
  if (strcmp(mode, "skip-left") == 0 || strcmp(mode, "skip-right") == 0) {
    unsigned neighbor =
        strcmp(mode, "skip-left") == 0 ? middle - 1 : middle + 1;
    corrupt(ordered[neighbor], size);
    __typed_alloc_v1_free(&d, ordered[middle]);
    corrupt(ordered[neighbor], size); /* Restore its live tag after the skip. */
    return 0;
  } else if (strcmp(mode, "left") == 0) {
    corrupt(ordered[middle - 1], size);
    __typed_alloc_v1_free(&d, ordered[middle]);
  } else if (strcmp(mode, "right") == 0) {
    corrupt(ordered[middle + 1], size);
    __typed_alloc_v1_free(&d, ordered[middle]);
  } else if (strcmp(mode, "retained") == 0) {
    irralloc_refcount_inc(ordered[middle + 1]);
    __typed_alloc_v1_free(&d, ordered[middle + 1]);
    corrupt(ordered[middle + 1], size);
    __typed_alloc_v1_free(&d, ordered[middle]);
  } else if (strcmp(mode, "quarantined") == 0) {
    __typed_alloc_v1_free(&d, ordered[middle + 1]);
    corrupt(ordered[middle + 1], size);
    __typed_alloc_v1_free(&d, ordered[middle]);
  } else if (strcmp(mode, "final") == 0) {
    irralloc_refcount_inc(ordered[middle]);
    __typed_alloc_v1_free(&d, ordered[middle]);
    corrupt(ordered[middle + 1], size);
    irralloc_refcount_dec(ordered[middle]);
  } else if (strcmp(mode, "moving") == 0) {
    corrupt(ordered[middle + 1], size);
    void *replacement = __typed_alloc_v1_realloc(&d, ordered[middle], 10000);
    assert(replacement);
  } else if (cleared || strcmp(mode, "privileged") == 0) {
    if (cleared)
      irralloc_refcount_inc(ordered[middle]);
    __typed_alloc_v1_free(&d, ordered[middle]);
    /* The middle page is inaccessible. Neighbor checks must skip it without
     * suppressing either neighbor's own validation or reclamation.
     */
    __typed_alloc_v1_free(&d, ordered[middle - 1]);
    __typed_alloc_v1_free(&d, ordered[middle + 1]);
    if (cleared)
      irralloc_refcount_dec(ordered[middle]);
    return 0;
  } else if (strcmp(mode, "unused") == 0) {
    __typed_alloc_v1_free(&d, ordered[middle + 1]);
    /* No-quarantine profile: unused neighbors are outside this new check's
     * scope. Existing inactive validation still applies before future reuse.
     */
    corrupt(ordered[middle + 1], size);
    __typed_alloc_v1_free(&d, ordered[middle]);
    return 0;
  } else {
    assert(strcmp(mode, "valid") == 0);
    /* Both slab boundaries, live neighbors and successively reclaimed slots. */
    for (unsigned i = 0; i < slots; i++)
      __typed_alloc_v1_free(&d, ordered[i]);
    /* A single used slot also exercises untouched neighboring storage. */
    void *single = __typed_alloc_v1_malloc(&d, size - TEST_CANARY);
    assert(single);
    __typed_alloc_v1_free(&d, single);
    return 0;
  }
  abort(); /* A corruption mode must fail inside the allocator first. */
}
