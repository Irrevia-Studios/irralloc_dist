#define _GNU_SOURCE
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <string.h>
#include <sys/mman.h>
#ifndef TEST_STATS
#define TEST_STATS 0
#endif
int main(void) {
  struct mallinfo2 before = irralloc_mallinfo2();
  void *a = irralloc_malloc(44), *b = irralloc_aligned_alloc(8192, 1),
       *zero = irralloc_malloc(0);
  assert(a && b && zero);
  size_t allocated =
      irralloc_malloc_usable_size(a) + irralloc_malloc_usable_size(b);
  struct mallinfo2 during = irralloc_mallinfo2();
  if (TEST_STATS) {
    assert(during.uordblks >= before.uordblks + allocated);
    assert(during.hblkhd >= during.uordblks && during.usmblks == during.hblkhd);
    assert(during.fordblks == during.hblkhd - during.uordblks);
  } else
    assert(during.uordblks == 0 && during.hblkhd == 0);
  irralloc_free(a);
  irralloc_free(b);
  irralloc_free(zero);
  struct mallinfo2 after = irralloc_mallinfo2();
  assert(after.uordblks == before.uordblks);
  int fd = memfd_create("irralloc-stats", MFD_CLOEXEC);
  assert(fd >= 0);
  FILE *file = fdopen(fd, "w+");
  assert(file);
  assert(irralloc_malloc_info(1, file) == -1 && errno == EINVAL);
  assert(irralloc_malloc_info(0, file) == 0);
  rewind(file);
  char buffer[65536];
  size_t n = fread(buffer, 1, sizeof(buffer) - 1, file);
  buffer[n] = 0;
  assert(strstr(buffer, "irralloc-1") && strstr(buffer, "</malloc>"));
  if (TEST_STATS)
    assert(strstr(buffer, "<heap") && strstr(buffer, "allocated_large"));
  fclose(file);
  return 0;
}
