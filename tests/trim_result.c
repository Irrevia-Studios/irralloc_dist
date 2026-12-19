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
  int first = irralloc_malloc_trim(0);
  int first_error = errno;
  int second = irralloc_malloc_trim(0);
  int second_error = errno;
  printf("quarantined trim results: %d then %d\n", first, second);
  return first == 1 && second == 0 && first_error == EDOM &&
                 second_error == EDOM
             ? 0
             : 1;
}
