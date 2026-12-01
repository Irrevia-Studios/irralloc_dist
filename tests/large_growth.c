#include "irralloc.h"
#include <assert.h>
#include <string.h>
int main(void) {
  size_t first = 40UL * 1024 * 1024;
  unsigned char *p = irralloc_malloc(first);
  assert(p);
  memset(p, 0x5e, first);
  p = irralloc_realloc(p, 65UL * 1024 * 1024);
  assert(p);
  for (size_t at = 0; at < first; at += 4096)
    assert(p[at] == 0x5e);
  assert(p[first - 1] == 0x5e);
  unsigned char *same = irralloc_realloc(p, 20UL * 1024 * 1024);
  assert(same == p);
  same = irralloc_realloc(p, 35UL * 1024 * 1024);
  assert(same == p);
  for (size_t at = 20UL * 1024 * 1024; at < 35UL * 1024 * 1024; at += 4096)
    assert(p[at] == 0);
  assert(p[20UL * 1024 * 1024 - 1] == 0x5e);
  irralloc_free(p);
  return 0;
}
