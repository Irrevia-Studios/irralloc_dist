#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

/* Internal observation fixture for the fixed 512-byte class. Run with slab
 * quarantine and guarded sampling disabled so a full slab has one reusable
 * slot. The fixture never modifies allocator-owned bytes. */
static uint64_t tag(const unsigned char *p) {
  uint64_t value;
  memcpy(&value, p + 504, sizeof(value));
  assert((value & 255) == 0);
  return value;
}

static void reuse(const struct typed_alloc_descriptor_v1 *d, unsigned char **p,
                  int trusted) {
  uint64_t before = tag(*p);
  uintptr_t previous = (uintptr_t)*p;
  unsigned char *resized = __typed_alloc_v1_realloc(d, *p, 499);
  assert(resized == *p && tag(resized) == before);
  resized = __typed_alloc_v1_realloc(d, resized, 500);
  assert(resized == *p && tag(resized) == before);
  if (!trusted)
    __typed_alloc_v1_refcount_inc(d, *p);
  __typed_alloc_v1_free(d, *p);
  if (!trusted) {
    assert(tag(*p) == before);
    __typed_alloc_v1_refcount_dec(d, *p);
  }
  *p = __typed_alloc_v1_malloc(d, 500);
  assert(*p && (uintptr_t)*p == previous && tag(*p) != before);
}

int main(int argc, char **argv) {
  assert(argc == 3);
  int private = strcmp(argv[1], "private") == 0;
  int trusted = strcmp(argv[2], "trusted") == 0;
  assert(private || strcmp(argv[1], "shared") == 0);
  assert(trusted || strcmp(argv[2], "ordinary") == 0);
  struct typed_alloc_descriptor_v1 d = {.abi_version = TYPED_ALLOC_ABI_VERSION,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .object_size = 500,
                                        .object_alignment = 16};
  d.identity[0] = 0xd5;
  if (trusted)
    assert(__typed_alloc_v1_register_access_assurances(
               &d, TYPED_ALLOC_ACCESS_ALL) == 0);
  if (private)
    assert(__typed_alloc_v1_isolate_type(&d) == 0);
  unsigned char *p[64];
  for (size_t i = 0; i < 64; ++i) {
    p[i] = __typed_alloc_v1_malloc(&d, 500);
    assert(p[i]);
  }
  for (size_t i = 0; i < 64; ++i)
    reuse(&d, &p[i], trusted);
  uint64_t inherited[64];
  for (size_t i = 0; i < 64; ++i)
    inherited[i] = tag(p[i]);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    for (size_t i = 0; i < 64; ++i) {
      assert(tag(p[i]) == inherited[i]);
      assert(__typed_alloc_v1_malloc_usable_size(&d, p[i]) == 500);
      reuse(&d, &p[i], trusted);
    }
    for (size_t i = 0; i < 64; ++i)
      __typed_alloc_v1_free(&d, p[i]);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child);
  assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
  for (size_t i = 0; i < 64; ++i) {
    assert(tag(p[i]) == inherited[i]);
    __typed_alloc_v1_free(&d, p[i]);
  }
  return 0;
}
