#define _GNU_SOURCE
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
static void inaccessible(void *p) {
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    *(volatile unsigned char *)p = 0;
    _exit(99);
  }
  int status = 0;
  assert(waitpid(child, &status, 0) == child);
  assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGSEGV);
}
int main(int argc, char **argv) {
  assert(argc == 2);
  void (*arm)(int);
  void *symbol = dlsym(RTLD_DEFAULT, "fixture_arm");
  assert(symbol);
  memcpy(&arm, &symbol, sizeof(arm));
  if (strcmp(argv[1], "metadata-commit") == 0) {
    static char text[4 * 4096 + 1];
    memset(text, 'm', sizeof(text) - 1);
    const struct typed_alloc_descriptor_v1 type = {.abi_version = 1,
                                                   .flags = TYPED_ALLOC_KNOWN,
                                                   .identity = {0x18, 0x6b},
                                                   .canonical_type = text};
    int (*restored)(void);
    symbol = dlsym(RTLD_DEFAULT, "fixture_metadata_rolled_back");
    assert(symbol);
    memcpy(&restored, &symbol, sizeof(restored));
    arm(17); /* Fail the next multi-page metadata commit. */
    assert(__typed_alloc_v1_malloc(&type, 32) == NULL && errno == ENOMEM);
    assert(restored());
    errno = EDOM;
    void *p = __typed_alloc_v1_malloc(&type, 32);
    assert(p && errno == EDOM);
    assert(__typed_alloc_v1_canonical_type(p, NULL, 0) == sizeof(text));
    __typed_alloc_v1_free(&type, p);
    return 0;
  }
  if (strncmp(argv[1], "growth-partial", 14) == 0) {
    unsigned char *p = irralloc_malloc(40UL * 1024 * 1024);
    assert(p);
    p[0] = 0x51;
    assert(irralloc_realloc(p, 20UL * 1024 * 1024) == p);
    arm(strcmp(argv[1], "growth-partial-fatal") == 0 ? 15 : 14);
    assert(irralloc_realloc(p, 35UL * 1024 * 1024) == NULL && errno == ENOMEM);
    void *(*partial)(void);
    symbol = dlsym(RTLD_DEFAULT, "fixture_partial_protection");
    assert(symbol);
    memcpy(&partial, &symbol, sizeof(partial));
    assert(partial() && p[0] == 0x51);
    assert(irralloc_malloc_usable_size(p) == 20UL * 1024 * 1024);
    inaccessible(partial());
    assert(irralloc_realloc(p, 35UL * 1024 * 1024) == p);
    assert(p[0] == 0x51 && p[20UL * 1024 * 1024] == 0);
    irralloc_free(p);
    return 0;
  }
  if (strncmp(argv[1], "hint-", 5) == 0) {
    void *warm = irralloc_malloc(1);
    assert(warm);
    int ignored = strcmp(argv[1], "hint-ignored") == 0;
    arm(ignored ? 11 : strcmp(argv[1], "hint-enomem") == 0 ? 9 : 10);
    errno = EDOM;
    unsigned char *p = irralloc_malloc(300001);
    assert(p && errno == EDOM);
    p[0] = 0x61;
    p[300000] = 0x62;
    int (*step)(void), (*bad)(void);
    symbol = dlsym(RTLD_DEFAULT, "fixture_mapping_step");
    assert(symbol);
    memcpy(&step, &symbol, sizeof(step));
    symbol = dlsym(RTLD_DEFAULT, "fixture_mapping_bad");
    assert(symbol);
    memcpy(&bad, &symbol, sizeof(bad));
    assert(step() == (ignored ? 1 : 2) && !bad());
    irralloc_free(p);
    irralloc_free(warm);
    return 0;
  }
  if (strcmp(argv[1], "map") == 0 || strcmp(argv[1], "map-large") == 0 ||
      strcmp(argv[1], "map-eagain") == 0 ||
      strcmp(argv[1], "map-large-eagain") == 0) {
    size_t size =
        strncmp(argv[1], "map-large", 9) == 0 ? 40UL * 1024 * 1024 : 48;
    int locked_limit = strstr(argv[1], "eagain") != NULL;
    unsigned char *p = irralloc_malloc(size);
    assert(p);
    memset(p, 0xe2, size);
    arm(locked_limit ? 16 : 1);
    assert(irralloc_realloc(p, size == 48 ? 300001 : 65UL * 1024 * 1024) ==
               NULL &&
           errno == ENOMEM);
    for (size_t i = 0; i < size; i++)
      assert(p[i] == 0xe2);
    if (locked_limit) {
      unsigned char *retry =
          irralloc_realloc(p, size == 48 ? 300001 : 65UL * 1024 * 1024);
      assert(retry);
      for (size_t i = 0; i < size; i++)
        assert(retry[i] == 0xe2);
      p = retry;
    }
    irralloc_free(p);
    return 0;
  }
  if (strcmp(argv[1], "commit") == 0 ||
      strcmp(argv[1], "commit-partial") == 0) {
    void *warm = irralloc_malloc(48);
    assert(warm);
    int partial = strcmp(argv[1], "commit-partial") == 0;
    arm(partial ? 14 : 7);
    assert(irralloc_malloc(TEST_MAX_SMALL - TEST_CANARY) == NULL &&
           errno == ENOMEM);
    if (partial) {
      void *(*changed)(void);
      symbol = dlsym(RTLD_DEFAULT, "fixture_partial_protection");
      assert(symbol);
      memcpy(&changed, &symbol, sizeof(changed));
      assert(changed());
      inaccessible(changed());
    }
    void *retry = irralloc_malloc(TEST_MAX_SMALL - TEST_CANARY);
    assert(retry);
    irralloc_free(retry);
    irralloc_free(warm);
    return 0;
  }
  int privileged = strcmp(argv[1], "fixed-privileged") == 0;
  if (strncmp(argv[1], "fixed-", 6) == 0) {
    unsigned char *p = irralloc_malloc(40UL * 1024 * 1024);
    assert(p);
    memset(p, 0xe3, 40UL * 1024 * 1024);
    if (privileged) {
      assert(irralloc_enable_privileged(1) == 0);
    }
    arm(strcmp(argv[1], "fixed-eagain") == 0 ? 12 : 13);
    unsigned char *q = irralloc_realloc(p, 65UL * 1024 * 1024);
    int (*calls)(void);
    symbol = dlsym(RTLD_DEFAULT, "fixture_fixed_calls");
    assert(symbol);
    memcpy(&calls, &symbol, sizeof(calls));
    void *(*hole)(void);
    symbol = dlsym(RTLD_DEFAULT, "fixture_hole");
    assert(symbol);
    memcpy(&hole, &symbol, sizeof(hole));
    if (hole()) {
      unsigned char resident = 0;
      assert(mincore(hole(), 4096, &resident) == 0);
      assert(*(volatile unsigned char *)hole() == 0x7d);
    }
    /* No destructive fixed destination operation may run, including when the
     * old allocation predates privileged mode. */
    assert(calls() == 0);
    assert(q);
    for (size_t i = 0; i < 40UL * 1024 * 1024; i += 4096)
      assert(q[i] == 0xe3);
    irralloc_free(q);
    return 0;
  }
  if (strcmp(argv[1], "hole") == 0) {
    unsigned char *p = irralloc_malloc(40UL * 1024 * 1024);
    assert(p);
    p[0] = 0x4a;
    void (*watch)(void *);
    symbol = dlsym(RTLD_DEFAULT, "fixture_watch");
    assert(symbol);
    memcpy(&watch, &symbol, sizeof(watch));
    watch(p);
    arm(5);
    unsigned char *q = irralloc_realloc(p, 65UL * 1024 * 1024);
    assert(q && q[0] == 0x4a);
    void *(*hole)(void);
    symbol = dlsym(RTLD_DEFAULT, "fixture_hole");
    assert(symbol);
    memcpy(&hole, &symbol, sizeof(hole));
    unsigned char *reuse = hole();
    assert(reuse == p && *reuse == 0x7d);
    assert(munmap(reuse, 4096) == 0);
    irralloc_free(q);
    return 0;
  }
  int unmap = strcmp(argv[1], "unmap") == 0;
  void *p = irralloc_malloc(unmap ? 40UL * 1024 * 1024 : 300001);
  assert(p);
  arm(unmap ? 6 : strcmp(argv[1], "protect") == 0 ? 2 : 4);
  irralloc_free(p);
  return 99;
}
