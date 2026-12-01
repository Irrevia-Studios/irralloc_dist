#include "irralloc.h"
#include <assert.h>
#include <pthread.h>
#include <stdint.h>
static void *moves(void *ignored) {
  (void)ignored;
  for (unsigned round = 0; round < 16; round++) {
    size_t n = 40UL * 1024 * 1024;
    unsigned char value = (unsigned char)(round + 17);
    unsigned char *p = irralloc_malloc(n);
    assert(p);
    for (size_t i = 0; i < n; i += 4096)
      p[i] = value;
    p[n - 1] = value;
    p = irralloc_realloc(p, 65UL * 1024 * 1024);
    assert(p);
    for (size_t i = 0; i < n; i += 4096)
      assert(p[i] == value);
    assert(p[n - 1] == value);
    irralloc_free(p);
  }
  return NULL;
}
static void *mappings(void *ignored) {
  (void)ignored;
  for (unsigned round = 0; round < 4000; round++) {
    size_t n = 200000 + round % 4096;
    unsigned char *p = irralloc_malloc(n);
    assert(p);
    p[0] = 0x73;
    p[n - 1] = 0x72;
    assert(irralloc_malloc_usable_size(p) >= n);
    assert(p[0] == 0x73 && p[n - 1] == 0x72);
    irralloc_free(p);
  }
  return NULL;
}
int main(void) {
  pthread_t a, b;
  assert(pthread_create(&a, NULL, moves, NULL) == 0);
  assert(pthread_create(&b, NULL, mappings, NULL) == 0);
  assert(pthread_join(a, NULL) == 0 && pthread_join(b, NULL) == 0);
  return 0;
}
