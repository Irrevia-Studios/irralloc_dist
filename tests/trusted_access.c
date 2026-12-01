/* Fault injection intentionally violates the registered access claims. It
 * distinguishes sampled active checks from retained allocator invariants.
 */
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static struct typed_alloc_descriptor_v1 descriptor(unsigned char id) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = TYPED_ALLOC_KNOWN,
                                        .identity = {0xa6},
                                        .object_size = 500,
                                        .object_alignment = 16};
  d.identity[31] = id;
  return d;
}

static void corrupt(unsigned char *p, size_t usable) {
  if (TEST_CANARY) {
    uint64_t tag;
    memcpy(&tag, p + usable, sizeof(tag));
    tag ^= UINT64_C(1) << 63;
    memcpy(p + usable, &tag, sizeof(tag));
  }
}

int main(int argc, char **argv) {
  assert(argc == 3 || argc == 4);
  const char *mode = argv[1];
  const int inject = strncmp(mode, "corrupt-", 8) == 0;
  if (inject)
    mode += 8;
  assert(argv[2][0] >= '0' && argv[2][0] <= '7' && argv[2][1] == '\0');
  uint32_t mask = (uint32_t)(argv[2][0] - '0');
  struct typed_alloc_descriptor_v1 d = descriptor(1), alias = descriptor(2);
  if (strcmp(mode, "flags") == 0) {
    assert(irralloc_privileged_flags() == 0);
    assert(irralloc_enable_privileged_with_flags(4) == -1 && errno == EINVAL);
    errno = EDOM;
    assert(irralloc_enable_privileged_with_flags(3) == 0 && errno == EDOM);
    assert(irralloc_privileged_flags() == 3);
    assert(irralloc_enable_privileged(1) == -1 && errno == EALREADY);
    assert(irralloc_enable_privileged_with_flags(0) == -1 && errno == EALREADY);
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
      assert(irralloc_privileged_flags() == 3);
      _exit(0);
    }
    int status = 0;
    assert(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
           WEXITSTATUS(status) == 0);
    return 0;
  }

  const int generic = strcmp(mode, "generic") == 0;
  const int unselected = strcmp(mode, "unselected") == 0;
  const int late = strcmp(mode, "late") == 0;
  if (!generic && !unselected && !late)
    assert(__typed_alloc_v1_register_access_assurances(&d, mask) == 0);
  if (argc == 4) {
    if (strcmp(argv[3], "private") == 0)
      assert(__typed_alloc_v1_isolate_type(&d) == 0);
    else if (strcmp(argv[3], "compiler") == 0)
      assert(irralloc_set_compiler_managed(1) == 0);
    else if (strcmp(argv[3], "privileged-opt-out") == 0)
      assert(irralloc_enable_privileged_with_flags(
                 IRRALLOC_PRIVILEGED_GUARD_OPT_OUT |
                 IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT) == 0);
    else if (strcmp(argv[3], "activate-late") != 0 &&
             strcmp(argv[3], "large") != 0) {
      assert(strcmp(argv[3], "privileged") == 0);
      assert(irralloc_enable_privileged(1) == 0);
    }
  }
  const int alias_source = strcmp(mode, "alias-source") == 0;
  const int aliased = alias_source || strcmp(mode, "alias") == 0;
  if (aliased) {
    assert(__typed_alloc_v1_register_access_assurances(&alias, 0) == 0);
    assert(__typed_alloc_v1_allow_alias(&d, &alias, 1) == 0);
  }
  const struct typed_alloc_descriptor_v1 *actual = alias_source ? &alias : &d;
  const size_t requested =
      argc == 4 && strcmp(argv[3], "large") == 0 ? 300001 : 500;
  unsigned char *p = generic ? irralloc_malloc(requested)
                             : __typed_alloc_v1_malloc(actual, requested);
  assert(p != NULL);
  memset(p, 0x51, 500);
  const size_t usable = generic
                            ? irralloc_malloc_usable_size(p)
                            : __typed_alloc_v1_malloc_usable_size(actual, p);
  assert(usable == requested);
  if (argc == 4 && strcmp(argv[3], "activate-late") == 0)
    assert(irralloc_enable_privileged_with_flags(
               IRRALLOC_PRIVILEGED_GUARD_OPT_OUT |
               IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT) == 0);
  if (late) {
    assert(__typed_alloc_v1_register_access_assurances(
               &d, TYPED_ALLOC_ACCESS_ALL) == -1);
    assert(errno == EBUSY);
  }
  const int moving = strcmp(mode, "move") == 0;
  const int held = moving && (mask & TYPED_ALLOC_ACCESS_LIFETIME) == 0;
  if (held)
    __typed_alloc_v1_refcount_inc(actual, p);
  if (strcmp(mode, "fork") == 0) {
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
      if (inject)
        corrupt(p, 512 - TEST_CANARY);
      __typed_alloc_v1_free(actual, p);
      _exit(0);
    }
    int status = 0;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    __typed_alloc_v1_free(actual, p);
    return 0;
  }
  if (inject || strcmp(mode, "lottery") == 0)
    corrupt(p, 512 - TEST_CANARY);
  errno = EDOM;
  struct typed_alloc_descriptor_v1 description;
  char text[128];
  if (strcmp(mode, "generic-free") == 0) {
    free(p);
    abort();
  } else if (strcmp(mode, "generic-realloc") == 0 ||
             strcmp(mode, "generic-overflow") == 0) {
    (void)irralloc_realloc(p, strcmp(mode, "generic-overflow") == 0 ? SIZE_MAX
                                                                    : 500);
    abort();
  } else if (strcmp(mode, "generic-query") == 0) {
    (void)irralloc_malloc_usable_size(p);
    abort();
  } else if (strcmp(mode, "generic-object") == 0) {
    (void)irralloc_malloc_object_size(p);
    abort();
  } else if (strcmp(mode, "generic-fast") == 0) {
    (void)irralloc_malloc_object_size_fast(p);
    abort();
  } else if (strcmp(mode, "generic-describe") == 0) {
    (void)__typed_alloc_v1_describe(p, &description);
    abort();
  } else if (strcmp(mode, "generic-canonical") == 0) {
    (void)__typed_alloc_v1_canonical_type(p, text, sizeof(text));
    abort();
  } else if (strcmp(mode, "generic-assurances") == 0) {
    (void)__typed_alloc_v1_access_assurances(p);
    abort();
  } else if (strcmp(mode, "unknown-alias") == 0) {
    assert(__typed_alloc_v1_allow_alias(&d, NULL, 0) == 0);
    __typed_alloc_v1_free(NULL, p);
    abort();
  } else if (strcmp(mode, "ref-inc") == 0 || strcmp(mode, "ref-dec") == 0) {
    if (strcmp(mode, "ref-inc") == 0)
      __typed_alloc_v1_refcount_inc(actual, p);
    else
      __typed_alloc_v1_refcount_dec(actual, p);
    abort();
  } else if (strcmp(mode, "generic-ref") == 0) {
    irralloc_refcount_inc(p);
    abort();
  } else if (strcmp(mode, "ref-wrong") == 0) {
    __typed_alloc_v1_refcount_inc(&alias, p);
    abort();
  } else if (strcmp(mode, "allowance") == 0) {
    (void)irralloc_refcount_unsafe_allow(p);
    abort();
  } else if (strcmp(mode, "metadata") == 0) {
    assert(__typed_alloc_v1_describe_checked(actual, p, &description) == 0);
    assert(memcmp(description.identity, actual->identity, 32) == 0);
    assert(description.canonical_type == NULL);
    assert(__typed_alloc_v1_canonical_type_checked(actual, p, text,
                                                   sizeof(text)) > 0);
    assert(__typed_alloc_v1_malloc_object_size(actual, p) == usable);
    __typed_alloc_v1_free(actual, p);
  } else if (strcmp(mode, "lottery") == 0) {
    /* Detection is probabilistic. At the configured rate the probability of
     * missing all attempts is at most exp(-64). Abort without the allocator
     * diagnostic if that bound is reached, so exhaustion is never a pass.
     */
    for (unsigned i = 0; i < 64u * TEST_TRUSTED_CANARY_SAMPLE_RATE; ++i)
      (void)__typed_alloc_v1_malloc_usable_size(actual, p);
    abort();
  } else if (strcmp(mode, "query") == 0) {
    assert(__typed_alloc_v1_malloc_usable_size(actual, p) == usable);
    assert(__typed_alloc_v1_access_assurances_checked(actual, p) == mask);
    assert(errno == EDOM);
    __typed_alloc_v1_free(actual, p);
  } else if (strcmp(mode, "realloc") == 0) {
    unsigned char *q = __typed_alloc_v1_realloc(actual, p, 499);
    assert(q == p && q[0] == 0x51 && q[498] == 0x51);
    assert(__typed_alloc_v1_access_assurances_checked(actual, q) == mask);
    __typed_alloc_v1_free(actual, q);
  } else if (moving) {
    unsigned char *q = __typed_alloc_v1_realloc(actual, p, 300001);
    assert(q != NULL && q != p && q[0] == 0x51 && q[499] == 0x51);
    assert(__typed_alloc_v1_access_assurances_checked(actual, q) == mask);
    __typed_alloc_v1_free(actual, q);
    if (held) {
      assert(__typed_alloc_v1_access_assurances_checked(actual, p) == mask &&
             p[0] == 0x51);
      __typed_alloc_v1_refcount_dec(actual, p);
    }
  } else if (strcmp(mode, "reference") == 0) {
    __typed_alloc_v1_refcount_inc(&d, p);
    __typed_alloc_v1_free(actual, p);
    assert(__typed_alloc_v1_access_assurances_checked(actual, p) == mask &&
           p[0] == 0x51);
    __typed_alloc_v1_refcount_dec(&d, p);
  } else if (aliased) {
    __typed_alloc_v1_free(alias_source ? &d : &alias, p);
  } else if (strcmp(mode, "mismatch") == 0) {
    __typed_alloc_v1_free(&alias, p);
    abort();
  } else if (strcmp(mode, "sized") == 0) {
    __typed_alloc_v1_free_sized(actual, p, 1024);
    abort();
  } else if (strcmp(mode, "interior") == 0) {
    __typed_alloc_v1_free(actual, p + 1);
    abort();
  } else {
    assert(strcmp(mode, "free") == 0 || generic || unselected || late);
    if (generic)
      free(p);
    else
      __typed_alloc_v1_free(actual, p);
    assert(errno == EDOM);
  }
  return 0;
}
