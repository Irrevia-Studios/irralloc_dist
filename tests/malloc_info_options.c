#include "irralloc.h"
#include <errno.h>
#include <malloc.h>
#include <stdio.h>

int main(void) {
  errno = EDOM;
  if (malloc_info(1, stdout) != EINVAL || errno != EDOM)
    return 1;
  if (irralloc_malloc_info(1, stdout) != -1 || errno != EINVAL)
    return 2;
  return 0;
}
