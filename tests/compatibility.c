#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

static struct typed_alloc_descriptor_v1 descriptor(unsigned char id) {
  struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                        .flags = 1,
                                        .object_size = 8,
                                        .object_alignment = 8,
                                        .canonical_type = "compatibility"};
  d.identity[31] = id;
  return d;
}
static void foreign(void) {
  int local = 0;
  void *mapping = mmap(NULL, 4096, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  assert(mapping != MAP_FAILED);
  void *pointers[] = {NULL, &local, mapping, (void *)(uintptr_t)1};
  for (size_t i = 0; i < sizeof(pointers) / sizeof(*pointers); ++i) {
    errno = EDOM;
    irralloc_refcount_inc(pointers[i]);
    irralloc_refcount_dec(pointers[i]);
    __typed_alloc_v1_refcount_inc((void *)(uintptr_t)1, pointers[i]);
    __typed_alloc_v1_refcount_dec((void *)(uintptr_t)1, pointers[i]);
    struct irralloc_refcount_unsafe_token t =
        irralloc_refcount_unsafe_allow(pointers[i]);
    assert(t.serial == 0 && t.allocation == 0);
    irralloc_refcount_unsafe_revoke(t);
    assert(errno == EDOM);
  }
  assert(munmap(mapping, 4096) == 0);
}
static void interior(size_t n) {
  struct typed_alloc_descriptor_v1 d = descriptor(1);
  assert(__typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_ALL) == 0);
  unsigned char *p = __typed_alloc_v1_malloc(&d, n);
  assert(p && n > 4);
  memset(p, 0x43, n);
  __typed_alloc_v1_refcount_inc(&d, p + 1);
  __typed_alloc_v1_refcount_inc(&d, p + n - 1);
  __typed_alloc_v1_free(&d, p);
  __typed_alloc_v1_refcount_dec(&d, p + n / 2);
  assert(p[0] == 0x43 && p[n - 1] == 0x43);
  __typed_alloc_v1_refcount_dec(&d, p + 3);
}
_Noreturn static void large_padding(size_t n, int typed) {
  struct typed_alloc_descriptor_v1 d = descriptor(1);
  assert(__typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_ALL) == 0);
  unsigned char *p = typed ? __typed_alloc_v1_aligned_alloc(&d, 8192, n)
                           : irralloc_aligned_alloc(8192, n);
  assert(p);
  size_t usable = irralloc_malloc_usable_size(p);
  unsigned char *tail = p + usable - 1;
  void *one_past = (void *)((uintptr_t)p + usable);
  *tail = 0x43;
  errno = EDOM;
  if (typed)
    __typed_alloc_v1_refcount_inc(&d, tail);
  else
    irralloc_refcount_inc(tail);
  /* The logical end is unmanaged even if the last mapped page extends past
   * it. Descriptor access and allowances must not promote it to a reference. */
  __typed_alloc_v1_refcount_inc((void *)(uintptr_t)1, one_past);
  __typed_alloc_v1_refcount_dec((void *)(uintptr_t)1, one_past);
  struct irralloc_refcount_unsafe_token token =
      irralloc_refcount_unsafe_allow(one_past);
  assert(token.serial == 0 && token.allocation == 0);
  if (typed) {
    __typed_alloc_v1_free(&d, p);
    assert(*tail == 0x43);
    __typed_alloc_v1_refcount_dec(&d, tail);
  } else {
    irralloc_free(p);
    assert(*tail == 0x43);
    irralloc_refcount_dec(tail);
  }
  assert(errno == EDOM);
  static const char completed[] = "logical-extent-final-release\n";
  assert(write(STDERR_FILENO, completed, sizeof(completed) - 1) ==
         (ssize_t)(sizeof(completed) - 1));
  (void)*(volatile unsigned char *)p;
  _exit(99);
}
_Noreturn static void shrink_interior(int typed) {
  const size_t original = 1024 * 1024, smaller = original / 2;
  struct typed_alloc_descriptor_v1 d = descriptor(1);
  assert(__typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_ALL) == 0);
  unsigned char *p =
      typed ? __typed_alloc_v1_malloc(&d, original) : irralloc_malloc(original);
  assert(p);
  unsigned char *tail = p + original - 1;
  *tail = 0x43;
  if (typed)
    __typed_alloc_v1_refcount_inc(&d, tail);
  else
    irralloc_refcount_inc(tail);
  unsigned char *q = typed ? __typed_alloc_v1_realloc(&d, p, smaller)
                           : irralloc_realloc(p, smaller);
  assert(q == p && irralloc_malloc_usable_size(q) == smaller);
  assert(*tail == 0x43);
  errno = EDOM;
  /* Copy an existing reference in the retained tail after the logical shrink.
   */
  if (typed) {
    __typed_alloc_v1_refcount_inc(&d, tail);
    __typed_alloc_v1_free(&d, q);
    __typed_alloc_v1_refcount_dec(&d, tail);
    assert(*tail == 0x43);
    __typed_alloc_v1_refcount_dec(&d, tail);
  } else {
    irralloc_refcount_inc(tail);
    irralloc_free(q);
    irralloc_refcount_dec(tail);
    assert(*tail == 0x43);
    irralloc_refcount_dec(tail);
  }
  assert(errno == EDOM);
  /* Final release must protect the mapping, rather than leak a lost count. */
  static const char completed[] = "retained-tail-final-release\n";
  assert(write(STDERR_FILENO, completed, sizeof(completed) - 1) ==
         (ssize_t)(sizeof(completed) - 1));
  (void)*(volatile unsigned char *)q;
  _exit(99);
}
static void shrink_allowance(void) {
  const size_t original = 1024 * 1024;
  assert(irralloc_enable_privileged(1) == 0);
  unsigned char *p = irralloc_malloc(original);
  assert(p);
  unsigned char *tail = p + original - 1;
  irralloc_refcount_inc(tail);
  assert(irralloc_realloc(p, original / 2) == p);
  struct irralloc_refcount_unsafe_token first =
      irralloc_refcount_unsafe_allow(tail);
  assert(first.serial != 0 && first.allocation == (uintptr_t)p);
  irralloc_free(p);
  /* The permanent retired mapping and its allowance retain the whole tail. */
  struct irralloc_refcount_unsafe_token second =
      irralloc_refcount_unsafe_allow(tail);
  assert(second.serial > first.serial && second.allocation == first.allocation);
  irralloc_refcount_unsafe_revoke(first);
  irralloc_refcount_unsafe_revoke(second);
}
static void alias(const char *mode) {
  struct typed_alloc_descriptor_v1 a = descriptor(1), b = descriptor(2),
                                   c = descriptor(3);
  assert(__typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_ALL) == 0);
  errno = EDOM;
  assert(__typed_alloc_v1_allow_alias(&a, &b,
                                      strcmp(mode, "alias-both") == 0) == 0);
  assert(errno == EDOM);
  assert(__typed_alloc_v1_allow_alias(&a, &b, 0) == 0);
  if (strcmp(mode, "alias-transitive") == 0) {
    assert(__typed_alloc_v1_allow_alias(&b, &c, 0) == 0);
    void *p = __typed_alloc_v1_malloc(&a, 500);
    __typed_alloc_v1_refcount_inc(&c, p);
    __typed_alloc_v1_free(&a, p);
    __typed_alloc_v1_refcount_dec(&c, p);
    return;
  }
  const struct typed_alloc_descriptor_v1 *recorded =
      strcmp(mode, "alias-reverse") == 0 || strcmp(mode, "alias-both") == 0
          ? &b
          : &a;
  const struct typed_alloc_descriptor_v1 *supplied = recorded == &a ? &b : &a;
  unsigned char *p = __typed_alloc_v1_malloc(recorded, 500);
  assert(p);
  __typed_alloc_v1_refcount_inc(supplied, p);
  if (strcmp(mode, "alias-reverse") == 0) {
    __typed_alloc_v1_refcount_dec(supplied, p);
    __typed_alloc_v1_free(recorded, p);
    return;
  }
  struct typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(memcmp(actual.identity, recorded->identity, 32) == 0);
  unsigned char *old = p;
  p = __typed_alloc_v1_realloc(supplied, p, 300001);
  assert(p);
  __typed_alloc_v1_free(supplied, p);
  __typed_alloc_v1_refcount_dec(supplied, old);
}
static void mismatch(const char *mode, size_t n) {
  struct typed_alloc_descriptor_v1 a = descriptor(1), b = descriptor(2);
  assert(__typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_ALL) == 0);
  if (strcmp(mode, "quiet-interior") == 0)
    assert(irralloc_suppress_interior_reference_warning(1) == 0);
  unsigned char *p = __typed_alloc_v1_malloc(&a, n);
  assert(p);
  unsigned char *q = p + (strcmp(mode, "mismatch") == 0 ? 0 : 1);
  __typed_alloc_v1_refcount_inc(&b, q);
  __typed_alloc_v1_free(&a, p);
  __typed_alloc_v1_refcount_dec(&b, q);
}
static void compiler_owned(size_t n) {
  assert(irralloc_set_compiler_managed(1) == 0);
  assert(irralloc_set_compiler_managed(1) == -1 && errno == EALREADY);
  assert(irralloc_set_zero_on_retire(1) == -1 && errno == EINVAL);
  unsigned char *p = irralloc_malloc(n);
  assert(p);
  p[0] = 0x37;
  irralloc_refcount_inc(p + 1);
  irralloc_free(p);
  assert(p[0] == 0x37);
  irralloc_refcount_dec(p + 2);
  p = irralloc_malloc(n);
  assert(p);
  irralloc_refcount_dec(p); /* Drop initial owning reference without free. */
  p = irralloc_malloc(n);
  assert(p);
  p[0] = 0x58;
  irralloc_refcount_inc(p);
  unsigned char *old = p;
  p = irralloc_realloc(p, n + 400001);
  assert(p && p[0] == 0x58 && old[0] == 0x58);
  irralloc_refcount_dec(old);
  irralloc_free(p);
}
static void compiler_late(size_t n) {
  unsigned char *manual = irralloc_malloc(n);
  assert(manual);
  manual[0] = 0x45;
  assert(irralloc_set_compiler_managed(1) == 0);
  unsigned char *compiler = irralloc_malloc(n);
  assert(compiler);
  /* First use must recover the old allocation's manual baseline, rather than
   * the process mode now applying to new allocations. Strict warnings abort
   * at this intentional underflow; ordinary profiles retain the owner. */
  irralloc_refcount_dec(manual);
  assert(manual[0] == 0x45);
  irralloc_free(manual);
  irralloc_refcount_dec(compiler);
}
static void zero_retired(size_t n, int write_after) {
  assert(irralloc_set_zero_on_retire(1) == 0);
  assert(irralloc_set_compiler_managed(1) == -1 && errno == EINVAL);
  unsigned char *p = irralloc_malloc(n);
  assert(p);
  memset(p, 0x7a, n);
  irralloc_refcount_inc(p);
  irralloc_free(p);
  if (write_after) {
    p[0] = 1;
    irralloc_refcount_dec(p);
    return;
  }
  pid_t child = fork();
  assert(child >= 0);
  if (child == 0) {
    for (size_t i = 0; i < n; ++i)
      if (p[i] != 0)
        _exit(7);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child);
  assert((WIFEXITED(status) && WEXITSTATUS(status) == 0) ||
         (WIFSIGNALED(status) && WTERMSIG(status) == SIGSEGV));
  irralloc_refcount_dec(p + 1);
}
static void unsafe_calls(const char *mode, size_t n) {
  unsigned char *p = irralloc_malloc(n);
  assert(p);
  p[0] = 0x35;
  irralloc_refcount_inc(p);
  struct irralloc_refcount_unsafe_token first =
      irralloc_refcount_unsafe_allow(p + 1);
  struct irralloc_refcount_unsafe_token second =
      irralloc_refcount_unsafe_allow(p);
  assert(first.serial && second.serial && first.serial != second.serial);
  irralloc_refcount_unsafe_revoke(first);
  if (strcmp(mode, "unsafe-realloc") == 0) {
    unsigned char *q = irralloc_realloc(p, n + 400001);
    assert(q && q[0] == 0x35 && p[0] == 0x35);
    irralloc_refcount_unsafe_revoke(second);
    irralloc_refcount_dec(p);
    irralloc_free(q);
    return;
  }
  if (strcmp(mode, "unsafe-underflow") == 0) {
    irralloc_refcount_unsafe_revoke(first);
    abort();
  }
  if (strcmp(mode, "unsafe-revoked") == 0) {
    irralloc_refcount_unsafe_revoke(second);
    irralloc_free(p);
    assert(p[0] == 0x35);
    irralloc_refcount_dec(p);
  } else {
    irralloc_free(p);
    /* Revocation must not dereference p, including after a large unmap. */
    irralloc_refcount_unsafe_revoke(second);
  }
}
static void privileged(int opt_out, size_t slots) {
  assert(irralloc_enable_privileged(opt_out) == 0);
  assert(irralloc_enable_privileged(!opt_out) == -1 && errno == EALREADY);
  size_t count = slots > 2048 - 16 ? 2048 : slots + 16;
  void *p[2048];
  uintptr_t old[2048];
  for (size_t i = 0; i < count; ++i) {
    p[i] = irralloc_malloc(500);
    assert(p[i]);
    old[i] = (uintptr_t)p[i];
  }
  for (size_t i = 0; i < count; ++i)
    irralloc_free(p[i]);
  irralloc_malloc_trim(0);
  for (size_t i = 0; i < count; ++i) {
    p[i] = irralloc_malloc(500);
    assert(p[i]);
    for (size_t j = 0; j < count; ++j)
      assert((uintptr_t)p[i] != old[j]);
  }
  for (size_t i = 0; i < count; ++i)
    irralloc_free(p[i]);
  struct irralloc_privileged_status state;
  assert(irralloc_get_privileged_status(&state) == 0);
  assert(state.enabled && state.guard_opt_out == (uint64_t)opt_out);
  assert(state.retired_bytes > 0 && !state.restart_recommended);
  if (!opt_out)
    assert(state.guard_attempts >= count && state.guard_fallbacks > 0);
}
static atomic_bool status_poll_started, stop_status_poll;

static void *poll_status(void *unused) {
  (void)unused;
  do {
    struct irralloc_privileged_status status;
    assert(irralloc_get_privileged_status(&status) == 0);
    assert(status.enabled && status.guard_opt_out);
    atomic_store(&status_poll_started, 1);
  } while (!atomic_load(&stop_status_poll));
  return NULL;
}

static void privileged_status_across_fork(void) {
  assert(irralloc_enable_privileged(1) == 0);
  pthread_t poller;
  assert(pthread_create(&poller, NULL, poll_status, NULL) == 0);
  while (!atomic_load(&status_poll_started))
    sched_yield();
  for (unsigned i = 0; i < 8; ++i) {
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
      struct irralloc_privileged_status status;
      assert(irralloc_get_privileged_status(&status) == 0);
      assert(status.enabled && status.guard_opt_out);
      _exit(0);
    }
    int result;
    assert(waitpid(child, &result, 0) == child);
    assert(WIFEXITED(result) && WEXITSTATUS(result) == 0);
  }
  atomic_store(&stop_status_poll, 1);
  assert(pthread_join(poller, NULL) == 0);
}

static void reused_zero(void) {
  uintptr_t history[256] = {0};
  int reused = 0;
  for (size_t iteration = 0; iteration < 4096; ++iteration) {
    unsigned char *p =
        irralloc_malloc(8184); /* Above guarded-sample eligibility. */
    assert(p);
    for (size_t i = 0; i < 8184; ++i)
      assert(p[i] == 0);
    for (size_t i = 0; i < 256; ++i)
      reused |= history[i] == (uintptr_t)p;
    history[iteration % 256] = (uintptr_t)p;
    memset(p, 0xa5, 8184);
    irralloc_free(p);
  }
  assert(reused);
}
static void permanent_allowance(const char *mode) {
  assert(irralloc_enable_privileged(1) == 0);
  void *p = irralloc_malloc(300001);
  assert(p);
  struct irralloc_refcount_unsafe_token token = {0};
  for (unsigned i = 0; i < 10000; ++i) {
    struct irralloc_refcount_unsafe_token next =
        irralloc_refcount_unsafe_allow(p);
    assert(next.serial > token.serial);
    token = next;
    irralloc_refcount_unsafe_revoke(token);
  }
  if (strcmp(mode, "permanent-active") == 0) {
    token = irralloc_refcount_unsafe_allow(p);
    irralloc_refcount_inc(p);
    irralloc_free(p);
    irralloc_refcount_unsafe_revoke(token);
  } else {
    irralloc_free(p);
  }
  struct irralloc_refcount_unsafe_token retired =
      irralloc_refcount_unsafe_allow(p);
  assert(retired.serial > token.serial);
  irralloc_refcount_unsafe_revoke(retired);
  if (strcmp(mode, "permanent-underflow") == 0)
    irralloc_refcount_unsafe_revoke(token);
}
static void compiler_shrink(int held) {
  assert(irralloc_set_compiler_managed(1) == 0);
  assert(irralloc_enable_privileged(1) == 0);
  unsigned char *p = irralloc_malloc(1024 * 1024);
  assert(p);
  unsigned char *tail = p + 768 * 1024;
  *tail = 0x43;
  struct irralloc_refcount_unsafe_token old = irralloc_refcount_unsafe_allow(p);
  assert(old.serial);
  irralloc_refcount_unsafe_revoke(
      old); /* Keep the inactive permanent identity. */
  if (held)
    irralloc_refcount_inc(tail);
  assert(irralloc_realloc(p, 512 * 1024) == p);
  if (held) {
    assert(*tail == 0x43);
    irralloc_refcount_dec(tail);
    assert(irralloc_realloc(p, 256 * 1024) == p);
  }
  /* The sole compiler owner does not keep discarded logical interiors live. */
  assert(irralloc_refcount_unsafe_allow(tail).serial == 0);
  __typed_alloc_v1_refcount_inc((void *)(uintptr_t)1, tail);
  __typed_alloc_v1_refcount_dec((void *)(uintptr_t)1, tail);
  irralloc_free(p);
  assert(irralloc_refcount_unsafe_allow(tail).serial == 0);
  /* Growth must extend that same inactive identity, including after retirement.
   */
  p = irralloc_malloc(1024 * 1024);
  assert(p && irralloc_realloc(p, 256 * 1024) == p);
  old = irralloc_refcount_unsafe_allow(p);
  assert(old.serial);
  irralloc_refcount_unsafe_revoke(old);
  assert(irralloc_realloc(p, 1024 * 1024) == p);
  irralloc_free(p);
  old = irralloc_refcount_unsafe_allow(p + 768 * 1024);
  assert(old.serial);
  irralloc_refcount_unsafe_revoke(old);
}
int main(int argc, char **argv) {
  assert(argc >= 2);
  const char *mode = argv[1];
  size_t n = argc > 2 ? (size_t)fixture_number(argv[2], 10, SIZE_MAX) : 500;
  if ((strcmp(mode, "gc") == 0 || strcmp(mode, "unsafe-realloc") == 0) &&
      n > SIZE_MAX - 400001) {
    fputs("fixture resize exceeds size_t\n", stderr);
    return 2;
  }
  if (strcmp(mode, "foreign") == 0)
    foreign();
  else if (strcmp(mode, "compiler-shrink") == 0)
    compiler_shrink(0);
  else if (strcmp(mode, "compiler-shrink-held") == 0)
    compiler_shrink(1);
  else if (strcmp(mode, "interior") == 0)
    interior(n);
  else if (strcmp(mode, "large-padding") == 0)
    large_padding(n, 0);
  else if (strcmp(mode, "large-padding-typed") == 0)
    large_padding(n, 1);
  else if (strcmp(mode, "shrink-interior") == 0)
    shrink_interior(0);
  else if (strcmp(mode, "shrink-interior-typed") == 0)
    shrink_interior(1);
  else if (strcmp(mode, "shrink-allowance") == 0)
    shrink_allowance();
  else if (strncmp(mode, "alias", 5) == 0)
    alias(mode);
  else if (strcmp(mode, "mismatch") == 0 ||
           strcmp(mode, "interior-mismatch") == 0 ||
           strcmp(mode, "quiet-interior") == 0)
    mismatch(mode, n);
  else if (strcmp(mode, "reuse-zero") == 0)
    reused_zero();
  else if (strcmp(mode, "gc") == 0)
    compiler_owned(n);
  else if (strcmp(mode, "compiler-late") == 0)
    compiler_late(n);
  else if (strncmp(mode, "zero-", 5) == 0)
    zero_retired(n, strcmp(mode, "zero-write") == 0);
  else if (strcmp(mode, "unsafe-repeat") == 0) {
    void *p = irralloc_malloc(500);
    assert(p);
    uintptr_t previous = 0;
    for (unsigned i = 0; i < 10000; ++i) {
      struct irralloc_refcount_unsafe_token token =
          irralloc_refcount_unsafe_allow(p);
      assert(token.serial > previous);
      previous = token.serial;
      irralloc_refcount_unsafe_revoke(token);
    }
    irralloc_free(p);
  } else if (strncmp(mode, "unsafe", 6) == 0)
    unsafe_calls(mode, n);
  else if (strcmp(mode, "privileged") == 0)
    privileged(0, n);
  else if (strcmp(mode, "privileged-opt-out") == 0)
    privileged(1, n);
  else if (strcmp(mode, "privileged-status-fork") == 0)
    privileged_status_across_fork();
  else if (strncmp(mode, "permanent-", 10) == 0)
    permanent_allowance(mode);
  else if (strcmp(mode, "exhaustion") == 0) {
    assert(irralloc_enable_privileged(1) == 0);
    for (size_t i = 0; i < 2000000; ++i) {
      void *p = irralloc_malloc(16376);
      if (!p) {
        assert(errno == ENOMEM &&
               irralloc_last_allocation_failure() == IRRALLOC_FAILURE_CAPACITY);
        return 0;
      }
      irralloc_free(p);
    }
    abort();
  } else if (strcmp(mode, "underflow") == 0) {
    unsigned char *p = irralloc_malloc(n);
    assert(p);
    p[0] = 0x34;
    irralloc_refcount_dec(p);
    assert(p[0] == 0x34);
    irralloc_free(p);
  } else
    abort();
  return 0;
}
