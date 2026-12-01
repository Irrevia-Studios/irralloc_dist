#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
static void *symbol(const char *name) {
  void *p = dlsym(RTLD_DEFAULT, name);
  assert(p);
  return p;
}
static int attempts(const char *name) {
  int (*f)(void);
  void *p = symbol(name);
  memcpy(&f, &p, sizeof(f));
  return f();
}
int main(int argc, char **argv) {
  assert(argc == 2);
  unsigned char *p = irralloc_malloc(500);
  assert(p);
  memset(p, 0x39, 500);
  if (strncmp(argv[1], "resize-", 7) == 0) {
    void (*arm)(void *, int);
    void *fp = symbol("fixture_resize_arm");
    memcpy(&arm, &fp, sizeof(arm));
    if (strcmp(argv[1], "resize-enomem") == 0) {
      irralloc_refcount_inc(p);
      arm(p, 3);
      errno = 0;
      assert(!irralloc_realloc(p, 300001) && errno == ENOMEM);
      assert(irralloc_realloc(p, 501) == p);
      irralloc_free(p);
      for (unsigned i = 0; i < 500; i++)
        assert(p[i] == 0x39);
      irralloc_refcount_dec(p);
      return 0;
    }
    if (strcmp(argv[1], "resize-query") == 0) {
      arm(p, 4);
      unsigned char *q = irralloc_realloc(p, 300001);
      assert(q && q[0] == 0x39);
      irralloc_free(q);
      return 0;
    }
    arm(p, strcmp(argv[1], "resize-free") == 0 ? 1 : 2);
    (void)irralloc_realloc(p, 300001);
    return 99;
  }
  if (strncmp(argv[1], "metadata-", 9) == 0) {
    void (*arm)(int);
    void *fp = symbol("fixture_metadata_fail");
    memcpy(&arm, &fp, sizeof(arm));
    arm(strcmp(argv[1], "metadata-enomem") == 0 ? 1 : 2);
    errno = 0;
    assert(!irralloc_malloc(12000) && errno == ENOMEM);
    for (unsigned i = 0; i < 500; i++)
      assert(p[i] == 0x39);
    irralloc_free(p);
    return 0;
  }
  irralloc_refcount_inc(p);
  irralloc_free(p);
  for (unsigned i = 0; i < 500; i++)
    assert(p[i] == 0x39);
  irralloc_refcount_dec(p);
  // A page-aligned power of two is an exact extent in both large-size modes.
  size_t extent = 512 * 1024;
  p = irralloc_aligned_alloc(65536, extent);
  assert(p);
  assert(irralloc_malloc_usable_size(p) == extent);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    *(volatile unsigned char *)(p + extent) = 1;
    _exit(99);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFSIGNALED(status) &&
         WTERMSIG(status) == SIGSEGV);
  irralloc_free(p);
  const char *mode = getenv("FIXTURE_PROTECTION");
  int pkey_attempts = attempts("fixture_pkey_attempts");
  if (mode && strcmp(mode, "key-present") == 0)
    assert(pkey_attempts > 0);
  else
    assert(pkey_attempts == 0);
  assert(attempts("fixture_guard_attempts") > 0);
  return 0;
}
