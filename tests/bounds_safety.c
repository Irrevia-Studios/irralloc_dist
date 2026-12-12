#include "irralloc.h"
#include <assert.h>
#include <errno.h>

#if defined(__has_feature)
#if __has_feature(bounds_safety) || __has_feature(bounds_attributes)
#define TEST_BOUNDS_SAFETY 1
#endif
#endif

#ifdef TEST_BOUNDS_SAFETY
int main(int argc, char **argv) {
  (void)argv;
  volatile size_t request = 23;
  const size_t size = request;
  unsigned char *p = (unsigned char *)irralloc_malloc(size);
  assert(p);

  volatile unsigned char *bytes = p;
  bytes[size - 1] = 7;
  if (argc == 2) {
    bytes[size] = 7;
    return 1;
  }

  volatile size_t huge = SIZE_MAX;
  assert(!irralloc_calloc(huge, 2) && errno == ENOMEM);
  assert(!irralloc_reallocarray(p, huge, 2) && errno == ENOMEM);
  assert(bytes[size - 1] == 7);
  p = (unsigned char *)irralloc_realloc(p, size + 1);
  assert(p && p[size - 1] == 7);
  p[size] = 9;
  irralloc_free(p);

  p = (unsigned char *)irralloc_pvalloc(size);
  assert(p);
  p[4095] = 1;
  irralloc_free(p);
  assert(!irralloc_pvalloc(huge) && errno == ENOMEM);

  p = (unsigned char *)__typed_alloc_v1_calloc(NULL, size, 2);
  assert(p && p[size * 2 - 1] == 0);
  assert(!__typed_alloc_v1_calloc(NULL, huge, 2) && errno == ENOMEM);
  char text[sizeof("unknown")];
  if (argc == 3) {
    (void)__typed_alloc_v1_canonical_type(p, text, request);
    return 1;
  }
  assert(__typed_alloc_v1_canonical_type(p, NULL, 0) == sizeof(text));
  assert(__typed_alloc_v1_canonical_type(p, text, sizeof(text)) ==
         sizeof(text));
  __typed_alloc_v1_free(NULL, p);

#ifdef __cplusplus
  p = static_cast<unsigned char *>(__typed_alloc_v1__Znam(NULL, size));
  p[size - 1] = 1;
  __typed_alloc_v1__ZdaPv(NULL, p);
#endif
  puts("allocation bounds checked");
}
#else
int main(void) { puts("allocation bounds instrumentation unavailable"); }
#endif
