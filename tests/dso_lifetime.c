#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <string.h>
int main(int argc, char **argv) {
  assert(argc == 2);
  void *module = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
  assert(module);
  const struct typed_alloc_descriptor_v1 *(*get)(void);
  void *symbol = dlsym(module, "module_descriptor");
  assert(symbol);
  memcpy(&get, &symbol, sizeof(get));
  const struct typed_alloc_descriptor_v1 *original = get();
  struct typed_alloc_descriptor_v1 expected = *original;
  expected.canonical_type = NULL;
#if TEST_ISOLATION
  assert(__typed_alloc_v1_isolate_type(original) == 0);
#endif
  void *p = __typed_alloc_v1_malloc(original, 64);
  assert(p);
  assert(dlclose(module) == 0);
  struct typed_alloc_descriptor_v1 copied;
  assert(__typed_alloc_v1_describe(p, &copied) == 0);
  assert(memcmp(copied.identity, expected.identity, 32) == 0 &&
         copied.object_size == 16);
  assert(copied.canonical_type == NULL);
  size_t needed = __typed_alloc_v1_canonical_type(p, NULL, 0);
  assert(needed == strlen("module-owned-canonical-text") + 1);
  char text[128];
  memset(text, 0x35, sizeof(text));
  assert(__typed_alloc_v1_canonical_type(p, text, 1) == needed &&
         text[0] == 0x35);
  assert(__typed_alloc_v1_canonical_type(p, text, sizeof(text)) == needed &&
         strcmp(text, "module-owned-canonical-text") == 0);
  __typed_alloc_v1_free_checked(&expected, p);
  return 0;
}
