#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
int main(int argc, char **argv) {
  assert(argc == 1 || argc == 2);
  if (argc == 2) {
    if (strcmp(argv[1], "compiler") == 0 ||
        strcmp(argv[1], "compiler-privileged") == 0)
      assert(irralloc_set_compiler_managed(1) == 0);
    if (strcmp(argv[1], "privileged") == 0 ||
        strcmp(argv[1], "compiler-privileged") == 0)
      assert(irralloc_enable_privileged(1) == 0);
  }
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .identity = {1},
                                        .canonical_type = "x"};
  const size_t classes[] = {
      0,     16,    32,    48,    64,    80,    96,    112,    128,   160,
      192,   224,   256,   320,   384,   448,   512,   640,    768,   896,
      1024,  1280,  1536,  1792,  2048,  2560,  3072,  3584,   4096,  5120,
      6144,  7168,  8192,  10240, 12288, 14336, 16384, 20480,  24576, 28672,
      32768, 40960, 49152, 57344, 65536, 81920, 98304, 114688, 131072};
  // A 4 KiB pool fits one record and all its lazy size-class list heads.
  // All ownership modes keep count arrays lazy until a reference API call.
  // No reference API is used here, even after exhausting the shared type pool.
  for (unsigned round = 0; round < 5; ++round) {
    for (size_t i = 0; i < sizeof(classes) / sizeof(classes[0]); ++i) {
      size_t requested = classes[i] ? classes[i] - 8 : 0;
      void *p = __typed_alloc_v1_malloc(&d, requested);
      assert(p);
      __typed_alloc_v1_free(&d, p);
    }
  }
  unsigned count;
  for (count = 2; count < 128; ++count) {
    struct typed_alloc_descriptor_v1 extra = d;
    extra.identity[0] = (unsigned char)count;
    errno = 0;
    void *p = __typed_alloc_v1_malloc(&extra, 4);
    if (!p) {
      assert(errno == ENOMEM);
      break;
    }
    __typed_alloc_v1_free(&extra, p);
  }
  assert(count > 2 && count < 128);
  assert(irralloc_last_allocation_failure() == IRRALLOC_FAILURE_METADATA);
  // The preceding allocation result survives alias registration even when
  // the separate metadata operation runs out of room.
  assert(irralloc_malloc(SIZE_MAX) == NULL && errno == ENOMEM);
  assert(irralloc_last_allocation_failure() == IRRALLOC_FAILURE_RESOURCE);
  for (count = 2; count < 128; ++count) {
    struct typed_alloc_descriptor_v1 extra = d;
    extra.identity[0] = (unsigned char)count;
    if (__typed_alloc_v1_allow_alias(&d, &extra, 0) == -1) {
      assert(errno == ENOMEM);
      break;
    }
  }
  assert(count < 128);
  assert(irralloc_last_allocation_failure() == IRRALLOC_FAILURE_RESOURCE);
  errno = EDOM;
  void *p = __typed_alloc_v1_malloc(&d, 4);
  assert(p && errno == EDOM);
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0 && actual.identity[0] == 1);
  __typed_alloc_v1_free(&d, p);
  // Keep anchors in multiple slabs so a counter array cannot recycle after
  // each move. Zero-reference moves must not require any optional metadata.
  void *held[256];
  for (unsigned i = 0; i < 256; ++i) {
    held[i] = irralloc_malloc(500);
    assert(held[i]);
    memset(held[i], 0x65, 500);
  }
  for (unsigned i = 0; i < 256; i += 2) {
    void *q = irralloc_realloc(held[i], 700);
    assert(q && q != held[i]);
    held[i] = q;
    for (unsigned j = 0; j < 500; ++j)
      assert(((unsigned char *)q)[j] == 0x65);
  }
  for (unsigned i = 0; i < 256; ++i)
    irralloc_free(held[i]);
  p = malloc(4);
  assert(p && errno == EDOM);
  free(p);
}
