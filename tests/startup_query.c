#include "irralloc.h"
#include <assert.h>
#include <errno.h>

static void startup_query(void) {
  int stack = 0;
  errno = EDOM;
  assert(irralloc_malloc_object_size_fast(&stack) == SIZE_MAX);
  assert(irralloc_malloc_object_size(&stack) == SIZE_MAX);
  assert(irralloc_malloc_object_size_fast(NULL) == 0);
  assert(irralloc_malloc_object_size(NULL) == 0);
  assert(errno == EDOM);
}
__attribute__((used, section(".preinit_array"))) static void (*const early)(
    void) = startup_query;
int main(void) {
  startup_query();
  return 0;
}
