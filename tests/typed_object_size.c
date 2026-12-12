#include "irralloc.h"
#include <assert.h>
#include <string.h>

#if !defined(__USE_FORTIFY_LEVEL) || __USE_FORTIFY_LEVEL != 3
#error "allocation object-size fixture requires glibc fortification level 3"
#endif

static void check_generic_sizes(void) {
  unsigned char *p = irralloc_malloc(23);
  assert(p && __builtin_object_size(p, 0) == 23);
  p = irralloc_realloc(p, 39);
  assert(p && __builtin_object_size(p, 0) == 39);
  p = irralloc_reallocarray(p, 7, 9);
  assert(p && __builtin_object_size(p, 0) == 63);
  irralloc_free(p);

  p = irralloc_calloc(7, 3);
  assert(p && __builtin_object_size(p + 5, 0) == 16);
  irralloc_free(p);

  p = irralloc_aligned_alloc(64, 37);
  assert(p && __builtin_object_size(p, 0) == 37);
  irralloc_free(p);

  p = irralloc_valloc(37);
  assert(p && __builtin_object_size(p, 0) == 37);
  irralloc_free(p);
}

static void check_typed_sizes(void) {
  unsigned char *p = __typed_alloc_v1_malloc(NULL, 23);
  assert(p && __builtin_object_size(p, 0) == 23);
  p = __typed_alloc_v1_realloc(NULL, p, 39);
  assert(p && __builtin_object_size(p, 0) == 39);
  p = __typed_alloc_v1_reallocarray(NULL, p, 7, 9);
  assert(p && __builtin_object_size(p, 0) == 63);
  __typed_alloc_v1_free(NULL, p);

  p = __typed_alloc_v1_calloc(NULL, 7, 3);
  assert(p && __builtin_object_size(p + 5, 0) == 16);
  __typed_alloc_v1_free(NULL, p);

  p = __typed_alloc_v1_aligned_alloc(NULL, 64, 37);
  assert(p && __builtin_object_size(p, 0) == 37);
  __typed_alloc_v1_free(NULL, p);
}

int main(int argc, char **argv) {
  check_generic_sizes();
  check_typed_sizes();

  volatile size_t runtime_count = 7;
  size_t count = runtime_count;
  const unsigned char source[32] = {1};
  int generic_overflow = argc > 1 && strcmp(argv[1], "generic-overflow") == 0;
  unsigned char *generic = irralloc_calloc(count, 3);
  assert(generic && __builtin_dynamic_object_size(generic, 0) == count * 3);
  volatile size_t generic_copy = generic_overflow ? 22 : 21;
  memcpy(generic, source, generic_copy);
  assert(generic[0] == 1);
  irralloc_free(generic);
  if (generic_overflow)
    return 0;

  unsigned char *p = __typed_alloc_v1_calloc(NULL, count, 3);
  assert(p && __builtin_dynamic_object_size(p, 0) == count * 3);

  volatile size_t copy_size = argc == 1 ? 21 : 22;
  memcpy(p, source, copy_size);
  assert(p[0] == 1);
  __typed_alloc_v1_free(NULL, p);
}
