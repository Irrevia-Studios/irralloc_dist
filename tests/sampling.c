/* Independent guarded-page tests. No allocator-internal addresses are exported.
 */
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#ifndef TEST_GUARDED_SLOTS
#define TEST_GUARDED_SLOTS 128
#endif
static size_t mapping(void *p, uintptr_t *base) {
  char maps[262144];
  int fd = open("/proc/self/maps", O_RDONLY);
  assert(fd >= 0);
  size_t n = 0;
  while (n < sizeof(maps) - 1) {
    ssize_t got = read(fd, maps + n, sizeof(maps) - 1 - n);
    if (got < 0 && errno == EINTR)
      continue;
    assert(got >= 0);
    if (got == 0)
      break;
    n += (size_t)got;
  }
  assert(n > 0 && n < sizeof(maps) - 1);
  close(fd);
  maps[n] = 0;
  for (char *line = maps; line && *line;) {
    uintptr_t begin, end;
    char permissions[5];
    assert(sscanf(line, "%lx-%lx %4s", &begin, &end, permissions) == 3);
    if ((uintptr_t)p >= begin && (uintptr_t)p < end) {
      assert(permissions[0] == 'r' && permissions[1] == 'w');
      *base = begin;
      return end - begin;
    }
    line = strchr(line, '\n');
    if (line)
      ++line;
  }
  abort();
}
static struct typed_alloc_descriptor_v1 tag(unsigned id) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = 1,
                                        .object_size = 4,
                                        .object_alignment = 4,
                                        .canonical_type = "sample-fixture"};
  d.identity[0] = 0xc4;
  d.identity[31] = (unsigned char)id;
  return d;
}
static void *sample(const struct typed_alloc_descriptor_v1 *d,
                    uintptr_t *base) {
  void *p = __typed_alloc_v1_malloc(d, 500);
  assert(p && (uintptr_t)p % 16 == 0);
  assert(mapping(p, base) == 4096);
  return p;
}
int main(int argc, char **argv) {
  uintptr_t base;
  struct typed_alloc_descriptor_v1 a = tag(1), b = tag(2);
  if (argc > 1) {
    unsigned char *p = sample(&a, &base);
    if (strcmp(argv[1], "left") == 0)
      *(volatile unsigned char *)(base - 1) = 1;
    else if (strcmp(argv[1], "right") == 0)
      *(volatile unsigned char *)(base + 4096) = 1;
    else if (strcmp(argv[1], "uaf") == 0) {
      free(p);
      *(volatile unsigned char *)p = 1;
    } else if (strcmp(argv[1], "wrong") == 0)
      __typed_alloc_v1_free(&b, p);
    else if (strcmp(argv[1], "strict") == 0) {
      assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
      free(p);
    } else if (strcmp(argv[1], "canary") == 0) {
      p[512 - TEST_CANARY] ^= 1;
      free(p);
    } else if (strcmp(argv[1], "sized") == 0)
      irralloc_free_sized(p, 16);
    else if (strcmp(argv[1], "protect") == 0 || strcmp(argv[1], "purge") == 0) {
      void *symbol = dlsym(RTLD_DEFAULT, "fixture_arm");
      assert(symbol);
      void (*arm)(int);
      memcpy(&arm, &symbol, sizeof(arm));
      arm(strcmp(argv[1], "protect") == 0 ? 2 : 4);
      free(p);
    } else
      abort();
    return 99;
  }
  struct mallinfo2 before = irralloc_mallinfo2();
  unsigned char *p = sample(&a, &base);
  memset(p, 0x58, 500);
  assert(irralloc_malloc_usable_size(p) == 500);
  assert(irralloc_malloc_object_size(p) == 500);
  assert(__typed_alloc_v1_malloc_object_size(&a, p) == 500);
  assert(irralloc_malloc_object_size(p + 7) == 493);
  assert(irralloc_malloc_object_size_fast(p) == 500);
  p = realloc(p, 501);
  assert(p);
  for (unsigned i = 0; i < 500; i++)
    assert(p[i] == 0x58);
  p = realloc(p, 300001);
  assert(p);
  for (unsigned i = 0; i < 500; i++)
    assert(p[i] == 0x58);
  p = realloc(p, 500);
  assert(p);
  for (unsigned i = 0; i < 500; i++)
    assert(p[i] == 0x58);
  struct typed_alloc_descriptor_v1 copy;
  assert(__typed_alloc_v1_describe(p, &copy) == 0 &&
         memcmp(copy.identity, a.identity, 32) == 0);
  errno = EDOM;
  free(p);
  assert(errno == EDOM);
  for (size_t align = 16; align <= 4096; align *= 2) {
    p = irralloc_aligned_alloc(align, 37);
    assert(p && (uintptr_t)p % align == 0);
    irralloc_free_aligned_sized(p, align, 37);
  }
  void *held[TEST_GUARDED_SLOTS + 4];
  size_t guarded = 0, shared = 0;
  for (size_t i = 0; i < TEST_GUARDED_SLOTS + 4; i++) {
    held[i] = malloc(500);
    assert(held[i]);
    if (mapping(held[i], &base) == 4096)
      ++guarded;
    else
      ++shared;
  }
  assert(guarded > 0 && guarded <= TEST_GUARDED_SLOTS && shared > 0);
  for (size_t i = 0; i < TEST_GUARDED_SLOTS + 4; i++)
    free(held[i]);
  assert(irralloc_mallinfo2().uordblks == before.uordblks);
  assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
  p = sample(&a, &base);
  __typed_alloc_v1_free(&a, p);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    void *q = sample(&a, &base);
    __typed_alloc_v1_free(&a, q);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
         WEXITSTATUS(status) == 0);
  return 0;
}
