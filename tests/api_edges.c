#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
int main(int argc, char **argv) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = 1,
                                        .identity = {0x7d},
                                        .object_size = 4,
                                        .object_alignment = 4,
                                        .canonical_type = "edge-int"};
  if (argc > 1) {
    if (strcmp(argv[1], "free-alignment") == 0) {
      void *p = malloc(300001);
      assert(p);
      irralloc_free_aligned_sized(p, 0, 300001);
      return 99;
    }
    if (strcmp(argv[1], "version") == 0)
      d.abi_version = 2;
    else if (strcmp(argv[1], "flags") == 0)
      d.flags = 4;
    else if (strcmp(argv[1], "unknown") == 0)
      d.flags = 0;
    else if (strcmp(argv[1], "alignment") == 0)
      d.object_alignment = 3;
    else if (strcmp(argv[1], "text") == 0) {
      char *text = malloc(1024 * 1024 + 2);
      assert(text);
      memset(text, 'a', 1024 * 1024 + 1);
      text[1024 * 1024 + 1] = 0;
      d.canonical_type = text;
    }
    (void)__typed_alloc_v1_malloc(&d, 37);
    return 99;
  }
  unsigned char storage[sizeof(void *) + 16];
  memset(storage, 0xa7, sizeof(storage));
  uintptr_t aligned = ((uintptr_t)storage + 7) & ~(uintptr_t)7;
  errno = EDOM;
  assert(irralloc_posix_memalign(NULL, 16, 37) == EINVAL && errno == EDOM);
  assert(irralloc_posix_memalign((void **)(aligned + 1), 16, 37) == EINVAL &&
         errno == EDOM);
  for (size_t i = 0; i < sizeof(storage); ++i)
    assert(storage[i] == 0xa7);
  assert(irralloc_malloc_info(0, NULL) == -1 && errno == EINVAL);
  void *p = __typed_alloc_v1_malloc(&d, 37);
  assert(p);
  unsigned char out[sizeof(d) + 16];
  memset(out, 0xa7, sizeof(out));
  uintptr_t boundary = ((uintptr_t)out + 7) & ~(uintptr_t)7;
  assert(__typed_alloc_v1_describe(p, (void *)(boundary + 1)) == -1 &&
         errno == EINVAL);
  for (size_t i = 0; i < sizeof(out); ++i)
    assert(out[i] == 0xa7);
  char text[32];
  memset(text, 0x73, sizeof(text));
  assert(__typed_alloc_v1_canonical_type(p, NULL, 0) == sizeof("edge-int"));
  assert(__typed_alloc_v1_canonical_type(p, text, 1) == sizeof("edge-int") &&
         text[0] == 0x73);
  assert(__typed_alloc_v1_canonical_type(p, NULL, 1) == 0 && errno == EINVAL);
  assert(__typed_alloc_v1_canonical_type(p, text, sizeof(text)) ==
         sizeof("edge-int"));
  assert(strcmp(text, "edge-int") == 0);
  __typed_alloc_v1_free(&d, p);
  p = malloc(37);
  assert(p);
  assert(__typed_alloc_v1_canonical_type(p, text, sizeof(text)) ==
         sizeof("unknown"));
  assert(strcmp(text, "unknown") == 0);
  free(p);
  return 0;
}
