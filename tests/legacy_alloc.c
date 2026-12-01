#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <malloc.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
  const size_t sizes[] = {0, 1, 4095, 4096, 4097, 131071, 300001};
  for (size_t i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
    size_t n = sizes[i];
    errno = EDOM;
    void *p = valloc(n);
    assert(p && (uintptr_t)p % 4096 == 0 && errno == EDOM);
    assert(malloc_usable_size(p) >= n && errno == EDOM);
    memset(p, 0x5a, n);
    p = realloc(p, n + 5000);
    assert(p && errno == EDOM);
    for (size_t j = 0; j < n; ++j)
      assert(((unsigned char *)p)[j] == 0x5a);
    free(p);
    assert(errno == EDOM);
    errno = ERANGE;
    p = pvalloc(n);
    size_t rounded = (n + 4095) & ~(size_t)4095;
    assert(p && (uintptr_t)p % 4096 == 0 && errno == ERANGE);
    assert(malloc_usable_size(p) >= rounded && errno == ERANGE);
    memset(p, 0xa5, rounded);
    free(p);
    assert(errno == ERANGE);
  }
  volatile size_t huge = SIZE_MAX;
  errno = 0;
  assert(!pvalloc(huge) && errno == ENOMEM);
  errno = 0;
  assert(!valloc(huge) && errno == ENOMEM);
}
