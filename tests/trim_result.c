#include "irralloc.h"
#include <errno.h>
#include <stdio.h>
#include <string.h>

int main(void) {
  const struct typed_alloc_descriptor_v1 type = {.abi_version = 1,
                                                 .flags = 1,
                                                 .identity = {0x4f},
                                                 .canonical_type =
                                                     "trim-result"};
  (void)irralloc_malloc_trim(0);
  void *p = __typed_alloc_v1_malloc(&type, 32768);
  if (!p)
    return 2;
  memset(p, 0x41, 32768);
  __typed_alloc_v1_free(&type, p);
  errno = EDOM;
  int result = irralloc_malloc_trim(0);
  int error = errno;
  printf("quarantined trim result: %d\n", result);
  return result == 1 && error == EDOM ? 0 : 1;
}
