#define _GNU_SOURCE
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <string.h>

int main(void) {
  void *p = irralloc_malloc(37);
  assert(p);
  irralloc_free(p);
  void (*finish)(void);
  void *symbol = dlsym(RTLD_DEFAULT, "fixture_bootstrap_finish");
  assert(symbol);
  memcpy(&finish, &symbol, sizeof(finish));
  finish();
  errno = EDOM;
  assert(__typed_alloc_v1_set_type_checking(3) == 0 && errno == EDOM);
  assert(__typed_alloc_v1_type_checking() == 3);
  return 0;
}
