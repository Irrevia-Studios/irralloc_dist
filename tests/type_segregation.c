/* Permanent slab/page ownership, without opt-in private regions. */
#include "irralloc.h"
#include <assert.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

enum { TYPES = 64, OBJECTS = 8, HISTORY = 262144 };
static uintptr_t pages[HISTORY];
static unsigned owners[HISTORY];
static pthread_mutex_t history_lock = PTHREAD_MUTEX_INITIALIZER;
static struct typed_alloc_descriptor_v1 tag(unsigned id) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .object_alignment = 16,
                                        .canonical_type =
                                            "segregation-fixture"};
  /* Identical digest prefixes, distinct full identities sharing worker arenas.
   */
  d.identity[0] = 0xa4;
  d.identity[31] = (unsigned char)(id + 1);
  return d;
}
static void observe(void *p, unsigned owner) {
  assert(p);
  size_t usable = irralloc_malloc_usable_size(p);
  uintptr_t first = (uintptr_t)p >> 12;
  uintptr_t last = ((uintptr_t)p + (usable ? usable - 1 : 0)) >> 12;
  assert(pthread_mutex_lock(&history_lock) == 0);
  for (uintptr_t page = first; page <= last; ++page) {
    size_t at = (size_t)(page ^ (page >> 17)) & (HISTORY - 1);
    size_t steps = 0;
    while (pages[at] && pages[at] != page) {
      assert(++steps < HISTORY);
      at = (at + 1) & (HISTORY - 1);
    }
    if (pages[at])
      assert(owners[at] == owner);
    else {
      pages[at] = page;
      owners[at] = owner;
    }
  }
  assert(pthread_mutex_unlock(&history_lock) == 0);
}
static void round_trip(unsigned round) {
  static const size_t sizes[] = {0, 4, 16, 127, 128, 500, 700, 4096};
  for (size_t n = 0; n < sizeof(sizes) / sizeof(*sizes); ++n) {
    void *held[TYPES + 3][OBJECTS];
    for (unsigned slot = 0; slot < OBJECTS; ++slot) {
      for (unsigned type = 0; type < TYPES + 3; ++type) {
        struct typed_alloc_descriptor_v1 d = tag(type);
        if (type == TYPES + 2)
          memset(d.identity, 0, sizeof(d.identity));
        void *p = type == TYPES       ? irralloc_malloc(sizes[n])
                  : type == TYPES + 1 ? __typed_alloc_v1_malloc(NULL, sizes[n])
                                      : __typed_alloc_v1_malloc(&d, sizes[n]);
        observe(p, type + 1);
        held[type][slot] = p;
      }
    }
    for (unsigned type = 0; type < TYPES + 3; ++type)
      for (unsigned slot = 0; slot < OBJECTS; ++slot)
        irralloc_free(held[type][slot]);
    (void)irralloc_malloc_trim(0);
  }
  struct typed_alloc_descriptor_v1 d = tag(round % TYPES);
  for (size_t alignment = 32; alignment <= 4096; alignment *= 2) {
    void *p = __typed_alloc_v1_aligned_alloc(&d, alignment, 37);
    assert((uintptr_t)p % alignment == 0);
    observe(p, round % TYPES + 1);
    __typed_alloc_v1_free(&d, p);
  }
}
static void bucket_collisions(void) {
  /* These distinct full digests share the intern bucket for entry version 1.
   * Selection is only an index: descriptions and permanent placement must
   * retain each complete identity through repeated lookup and reclamation. */
  static const unsigned char keys[] = {162, 201};
  for (unsigned round = 0; round < 64; ++round) {
    for (size_t i = 0; i < sizeof(keys) / sizeof(*keys); ++i) {
      struct typed_alloc_descriptor_v1 d = tag(0), actual = {0};
      memset(d.identity + 24, 0, 8);
      d.identity[24] = keys[i];
      void *p = __typed_alloc_v1_malloc(&d, 128);
      observe(p, TYPES + 4 + (unsigned)i);
      assert(__typed_alloc_v1_describe(p, &actual) == 0);
      assert(memcmp(actual.identity, d.identity, sizeof(d.identity)) == 0);
      __typed_alloc_v1_free(&d, p);
    }
  }
}
static void *arena_worker(void *argument) {
  const struct typed_alloc_descriptor_v1 *d = argument;
  /* Above one page, so sampled pages cannot obscure the slab arena. */
  return __typed_alloc_v1_malloc(d, 8192);
}
static void arena_shards(void) {
  struct typed_alloc_descriptor_v1 d = tag(TYPES + 10);
  pthread_t threads[4];
  void *held[4];
  for (unsigned i = 0; i < 4; ++i)
    assert(pthread_create(&threads[i], NULL, arena_worker, &d) == 0);
  for (unsigned i = 0; i < 4; ++i) {
    assert(pthread_join(threads[i], &held[i]) == 0 && held[i]);
    struct typed_alloc_descriptor_v1 actual = {0};
    assert(__typed_alloc_v1_describe(held[i], &actual) == 0);
    assert(memcmp(actual.identity, d.identity, sizeof(d.identity)) == 0);
  }
  int separated = 0;
  for (unsigned i = 1; i < 4; ++i) {
    uintptr_t a = (uintptr_t)held[0], b = (uintptr_t)held[i];
    uintptr_t distance = a > b ? a - b : b - a;
    /* One class occupies at most CLASS_REGION_SIZE bytes. Different arenas
     * start multiple class regions apart, independently of randomized offsets.
     */
    separated |= distance > 2 * (uintptr_t)TEST_CLASS_REGION_SIZE;
  }
  assert(separated == (TEST_N_ARENA > 1));
  /* Return every allocation from a different thread than its allocating owner.
   */
  for (unsigned i = 0; i < 4; ++i)
    __typed_alloc_v1_free(&d, held[i]);
}
static void *worker(void *argument) {
  unsigned id = *(unsigned *)argument;
  struct typed_alloc_descriptor_v1 d = tag(id);
  for (unsigned i = 0; i < 1000; ++i) {
    unsigned char *p = __typed_alloc_v1_malloc(&d, 16);
    observe(p, id + 1);
    memset(p, 0x53, 16);
    __typed_alloc_v1_refcount_inc(&d, p);
    unsigned char *q = __typed_alloc_v1_realloc(&d, p, 700);
    assert(q && q != p && p[0] == 0x53 && q[15] == 0x53);
    observe(q, id + 1);
    __typed_alloc_v1_refcount_dec(&d, p);
    __typed_alloc_v1_free(&d, q);
  }
  return NULL;
}
int main(int argc, char **argv) {
  if (argc > 1 && strcmp(argv[1], "arena-shards") == 0) {
    arena_shards();
    return 0;
  }
  if (argc > 1 && strcmp(argv[1], "threads") == 0) {
    pthread_t threads[8];
    unsigned ids[8];
    for (unsigned i = 0; i < 8; ++i) {
      ids[i] = i;
      assert(pthread_create(&threads[i], NULL, worker, &ids[i]) == 0);
    }
    for (unsigned i = 0; i < 8; ++i)
      assert(pthread_join(threads[i], NULL) == 0);
    return 0;
  }
  bucket_collisions();
  for (unsigned round = 0; round < 4; ++round)
    round_trip(round);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    round_trip(5);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
         WEXITSTATUS(status) == 0);
  round_trip(6);
}
