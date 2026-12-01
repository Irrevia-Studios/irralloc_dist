/* Create a real tombstone in bucket zero, then query its reserved marker.
 * An independent hash computes the known initial 128-entry table bucket.
 * Fewer than 64 live entries keep rehashes at this initial capacity. */
#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <string.h>
static size_t bucket(void *p) {
  uint64_t v = (uintptr_t)p >> 12;
  v ^= v >> 30;
  v *= UINT64_C(0xbf58476d1ce4e5b9);
  v ^= v >> 27;
  v *= UINT64_C(0x94d049bb133111eb);
  return (v ^ (v >> 31)) & 127;
}
int main(int argc, char **argv) {
  assert(argc == 2);
  void *held[32];
  for (unsigned batch = 0; batch < 1024; ++batch) {
    unsigned count = 0;
    for (; count < 32; ++count) {
      held[count] = irralloc_malloc(200000);
      assert(held[count]);
      if (bucket(held[count]) == 0) {
        /* Keep other entries alive: incorrectly removing a tombstone would
         * otherwise abort only because the live-entry count underflows. */
        void *anchor = irralloc_malloc(200000);
        assert(anchor);
        irralloc_free(held[count]);
        void *marker = (void *)(uintptr_t)1;
        if (strcmp(argv[1], "foreign-size") == 0)
          return irralloc_malloc_object_size(marker) == SIZE_MAX ? 0 : 99;
        if (strcmp(argv[1], "free") == 0)
          irralloc_free(marker);
        else if (strcmp(argv[1], "usable") == 0)
          (void)irralloc_malloc_usable_size(marker);
        else {
          assert(strcmp(argv[1], "realloc") == 0);
          (void)irralloc_realloc(marker, 16);
        }
        return 99;
      }
    }
    for (unsigned i = 0; i < count; ++i)
      irralloc_free(held[i]);
  }
  return 98; /* Failure to create the precise regression precondition. */
}
