#define _GNU_SOURCE
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static struct typed_alloc_descriptor_v1 descriptor(unsigned id) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = TYPED_ALLOC_ABI_VERSION,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .object_size = 64,
                                        .object_alignment = 16,
                                        .canonical_type =
                                            "access-assurance-fixture"};
  d.identity[30] = (unsigned char)(id >> 8);
  d.identity[31] = (unsigned char)id;
  return d;
}

static void basic(void) {
  assert(__typed_alloc_v1_access_assurances(NULL) == 0);
  errno = EDOM;
  assert(__typed_alloc_v1_register_access_assurances(NULL, 8) == -1);
  assert(errno == EINVAL);
  assert(__typed_alloc_v1_register_access_assurances(NULL, 0) == -1);
  assert(errno == EINVAL);
  struct typed_alloc_descriptor_v1 unknown = {.abi_version = 1};
  assert(__typed_alloc_v1_register_access_assurances(&unknown, 1) == -1);
  assert(errno == EINVAL);
  for (uint32_t mask = 0; mask <= TYPED_ALLOC_ACCESS_ALL; ++mask) {
    struct typed_alloc_descriptor_v1 d = descriptor(1 + mask);
    errno = EDOM;
    assert(__typed_alloc_v1_register_access_assurances(&d, mask) == 0);
    assert(errno == EDOM);
    unsigned char *p = __typed_alloc_v1_malloc(&d, 64);
    assert(p != NULL);
    memset(p, 0x51, 64);
    assert(__typed_alloc_v1_access_assurances_checked(&d, p) == mask);
    assert(errno == EDOM);
    assert(__typed_alloc_v1_realloc(&d, p, SIZE_MAX) == NULL &&
           errno == ENOMEM);
    assert(__typed_alloc_v1_access_assurances_checked(&d, p) == mask &&
           p[0] == 0x51);
    const int held = (mask & TYPED_ALLOC_ACCESS_LIFETIME) == 0;
    if (held)
      __typed_alloc_v1_refcount_inc(&d, p);
    unsigned char *q = __typed_alloc_v1_realloc(&d, p, 300001);
    assert(q != NULL && q != p && q[0] == 0x51 && q[63] == 0x51);
    assert(__typed_alloc_v1_access_assurances_checked(&d, q) == mask);
    __typed_alloc_v1_free(&d, q);
    if (held) {
      assert(__typed_alloc_v1_access_assurances_checked(&d, p) == mask);
      __typed_alloc_v1_refcount_dec(&d, p);
    }
    assert(__typed_alloc_v1_register_access_assurances(&d, mask) == 0);
    assert(__typed_alloc_v1_register_access_assurances(&d, mask ^ 1u) == -1);
    assert(errno == EALREADY);
    void *zero = __typed_alloc_v1_malloc(&d, 0);
    assert(zero != NULL &&
           __typed_alloc_v1_access_assurances_checked(&d, zero) == mask);
    __typed_alloc_v1_free(&d, zero);
  }
  const size_t sizes[] = {0, 64, 300001, 64};
  void *p = NULL;
  for (unsigned index = 0; index < 4; ++index) {
    struct typed_alloc_descriptor_v1 late = descriptor(1000 + index);
    p = __typed_alloc_v1_aligned_alloc(&late, index == 3 ? 8192 : 16,
                                       sizes[index]);
    assert(p != NULL && __typed_alloc_v1_access_assurances(p) == 0);
    free(p);
    assert(__typed_alloc_v1_register_access_assurances(&late, 0) == -1);
    assert(errno == EBUSY);
  }
  p = irralloc_malloc(64);
  assert(p != NULL && __typed_alloc_v1_access_assurances(p) == 0);
  free(p);

  struct typed_alloc_descriptor_v1 a = descriptor(101), b = descriptor(102);
  assert(__typed_alloc_v1_register_access_assurances(
             &a, TYPED_ALLOC_ACCESS_ALL) == 0);
  assert(__typed_alloc_v1_register_access_assurances(
             &b, TYPED_ALLOC_ACCESS_BOUNDS) == 0);
  assert(__typed_alloc_v1_allow_alias(&a, &b, 0) == 0);
  p = __typed_alloc_v1_malloc(&a, 64);
  assert(p != NULL);
  void *replacement = __typed_alloc_v1_realloc(&b, p, 300001);
  assert(replacement != NULL);
  assert(__typed_alloc_v1_access_assurances_checked(&b, replacement) ==
         TYPED_ALLOC_ACCESS_ALL);
  __typed_alloc_v1_free(&b, replacement);
  p = __typed_alloc_v1_malloc(&b, 64);
  assert(p != NULL &&
         __typed_alloc_v1_access_assurances(p) == TYPED_ALLOC_ACCESS_BOUNDS);
  free(p);
}

struct race {
  pthread_barrier_t gate;
  struct typed_alloc_descriptor_v1 d;
  int result;
  int error;
  uint32_t observed;
};

static void wait_gate(pthread_barrier_t *gate) {
  int result = pthread_barrier_wait(gate);
  assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
}

static void *register_worker(void *argument) {
  struct race *race = argument;
  wait_gate(&race->gate);
  race->result = __typed_alloc_v1_register_access_assurances(
      &race->d, TYPED_ALLOC_ACCESS_ALL);
  race->error = errno;
  return NULL;
}

static void *allocate_worker(void *argument) {
  struct race *race = argument;
  wait_gate(&race->gate);
  void *p = __typed_alloc_v1_malloc(&race->d, 64);
  assert(p != NULL);
  race->observed = __typed_alloc_v1_access_assurances_checked(&race->d, p);
  __typed_alloc_v1_free(&race->d, p);
  return NULL;
}

static void concurrent(void) {
  for (unsigned index = 0; index < 32; ++index) {
    struct race race = {.d = descriptor(200 + index)};
    pthread_t registration, allocation;
    assert(pthread_barrier_init(&race.gate, NULL, 2) == 0);
    assert(pthread_create(&registration, NULL, register_worker, &race) == 0);
    assert(pthread_create(&allocation, NULL, allocate_worker, &race) == 0);
    assert(pthread_join(registration, NULL) == 0);
    assert(pthread_join(allocation, NULL) == 0);
    assert(pthread_barrier_destroy(&race.gate) == 0);
    if (race.result == 0)
      assert(race.observed == TYPED_ALLOC_ACCESS_ALL);
    else
      assert(race.result == -1 && race.error == EBUSY && race.observed == 0);
  }
}

static void compiler_owned(void) {
  struct typed_alloc_descriptor_v1 d = descriptor(300);
  assert(irralloc_set_compiler_managed(1) == 0);
  assert(__typed_alloc_v1_register_access_assurances(
             &d, TYPED_ALLOC_ACCESS_ALL) == 0);
  void *p = __typed_alloc_v1_malloc(&d, 64);
  assert(p != NULL);
  assert(__typed_alloc_v1_access_assurances_checked(&d, p) ==
         TYPED_ALLOC_ACCESS_ALL);
  void *q = __typed_alloc_v1_realloc(&d, p, 300001);
  assert(q != NULL);
  __typed_alloc_v1_free(&d, q);
}

static void inherited(void) {
  struct typed_alloc_descriptor_v1 d = descriptor(400);
  assert(__typed_alloc_v1_register_access_assurances(
             &d, TYPED_ALLOC_ACCESS_ALL) == 0);
  void *p = __typed_alloc_v1_malloc(&d, 64);
  assert(p != NULL);
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    assert(__typed_alloc_v1_access_assurances_checked(&d, p) ==
           TYPED_ALLOC_ACCESS_ALL);
    assert(__typed_alloc_v1_register_access_assurances(
               &d, TYPED_ALLOC_ACCESS_ALL) == 0);
    assert(__typed_alloc_v1_register_access_assurances(&d, 0) == -1 &&
           errno == EALREADY);
    __typed_alloc_v1_free(&d, p);
    _exit(0);
  }
  int status = 0;
  assert(waitpid(child, &status, 0) == child);
  assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
  assert(__typed_alloc_v1_access_assurances_checked(&d, p) ==
         TYPED_ALLOC_ACCESS_ALL);
  __typed_alloc_v1_free(&d, p);
}

static void isolated(void) {
  for (unsigned order = 0; order < 2; ++order) {
    struct typed_alloc_descriptor_v1 d = descriptor(500 + order);
    if (order == 0)
      assert(__typed_alloc_v1_isolate_type(&d) == 0);
    assert(__typed_alloc_v1_register_access_assurances(
               &d, TYPED_ALLOC_ACCESS_ALL) == 0);
    if (order != 0)
      assert(__typed_alloc_v1_isolate_type(&d) == 0);
    void *p = __typed_alloc_v1_malloc(&d, 64);
    assert(p != NULL && __typed_alloc_v1_access_assurances_checked(&d, p) ==
                            TYPED_ALLOC_ACCESS_ALL);
    __typed_alloc_v1_free(&d, p);
  }
}

int main(int argc, char **argv) {
  assert(argc == 2);
  if (strcmp(argv[1], "basic") == 0)
    basic();
  else if (strcmp(argv[1], "race") == 0)
    concurrent();
  else if (strcmp(argv[1], "compiler") == 0)
    compiler_owned();
  else if (strcmp(argv[1], "fork") == 0)
    inherited();
  else if (strcmp(argv[1], "isolated") == 0)
    isolated();
  else
    abort();
  return 0;
}
