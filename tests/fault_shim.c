#define _GNU_SOURCE
#include <errno.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>
static atomic_int mode = 0;
static void *reused_hole = NULL;
static void *watched_source = NULL;
static atomic_int fixed_calls;
static atomic_int mapping_step;
static atomic_int mapping_bad;
static void *partial_protection = NULL;
static _Thread_local int fail_fallback;
enum { METADATA_COMMIT_FAILURE = 17 };
static _Thread_local void *failed_metadata;
static _Thread_local size_t failed_metadata_length;
static _Thread_local int metadata_rolled_back;
void fixture_arm(int next) {
  if (next == METADATA_COMMIT_FAILURE) {
    failed_metadata = NULL;
    failed_metadata_length = 0;
    metadata_rolled_back = 0;
  }
  atomic_store(&mode, next);
}
void fixture_watch(void *source) { watched_source = source; }
int fixture_fixed_calls(void) { return atomic_load(&fixed_calls); }
void *fixture_hole(void) { return reused_hole; }
int fixture_mapping_step(void) { return atomic_load(&mapping_step); }
int fixture_mapping_bad(void) { return atomic_load(&mapping_bad); }
void *fixture_partial_protection(void) { return partial_protection; }
int fixture_metadata_rolled_back(void) { return metadata_rolled_back; }
static int consume(int expected) {
  return atomic_compare_exchange_strong(&mode, &expected, 0);
}
static int fail_metadata_commit(void *p, size_t n, int prot) {
  if (prot != (PROT_READ | PROT_WRITE) || n < 8192 ||
      atomic_load(&mode) != METADATA_COMMIT_FAILURE)
    return 0;
  if (failed_metadata == NULL) {
    failed_metadata = p;
    failed_metadata_length = n;
  } else if (p != failed_metadata || n != failed_metadata_length) {
    _exit(94);
  }
  /* Model a commit failure, including any ordinary-protection retry. Keep
   * the backing intact and observe whether the same extent is revoked. */
  errno = ENOMEM;
  return 1;
}
void *mmap(void *p, size_t n, int prot, int flags, int fd, off_t off) {
  if (fail_fallback) {
    int error = fail_fallback;
    fail_fallback = 0;
    errno = error;
    return MAP_FAILED;
  }
  int error = consume(16) ? EAGAIN : consume(1) ? ENOMEM : 0;
  if (error) {
    fail_fallback = error;
    errno = error;
    return MAP_FAILED;
  }
  int next = atomic_load(&mode);
  if (next >= 9 && next <= 11) {
    int step = atomic_fetch_add(&mapping_step, 1);
    if (prot != PROT_NONE || flags & (MAP_FIXED | MAP_FIXED_NOREPLACE) ||
        (step == 0 && (uintptr_t)p < (UINT64_C(1) << 47)) ||
        (step != 0 && p != NULL))
      atomic_store(&mapping_bad, 1);
    if (step == 0 && next != 11) {
      errno = next == 9 ? ENOMEM : EINVAL;
      return MAP_FAILED;
    }
    atomic_store(&mode, 0);
    /* Simulate a kernel ignoring the hint while mapping real usable storage. */
    p = NULL;
  }
  return (void *)syscall(SYS_mmap, p, n, (long)prot, (long)flags, (long)fd,
                         off);
}
int mprotect(void *p, size_t n, int prot) {
  if (fail_metadata_commit(p, n, prot))
    return -1;
  if (prot == (PROT_READ | PROT_WRITE) && n >= 8192 &&
      (atomic_load(&mode) == 14 || atomic_load(&mode) == 15)) {
    int rollback_failure = consume(15);
    if (!rollback_failure && !consume(14))
      _exit(96);
    /* mprotect iterates VMAs without rolling back earlier changes on error. */
    if (syscall(SYS_mprotect, p, 4096UL, (long)prot) != 0)
      _exit(95);
    partial_protection = p;
    if (rollback_failure)
      atomic_store(&mode, 2);
    errno = ENOMEM;
    return -1;
  }
  if (prot == PROT_READ && consume(8)) {
    errno = ENOMEM;
    return -1;
  }
  if (prot == PROT_NONE && consume(2)) {
    errno = ENOMEM;
    return -1;
  }
  if (prot == (PROT_READ | PROT_WRITE) && n >= 32768 && consume(7)) {
    errno = ENOMEM;
    return -1;
  }
  int result = (int)syscall(SYS_mprotect, p, n, (long)prot);
  if (result == 0 && prot == PROT_NONE && p == failed_metadata &&
      n == failed_metadata_length && consume(METADATA_COMMIT_FAILURE))
    metadata_rolled_back = 1;
  return result;
}
int pkey_mprotect(void *p, size_t n, int prot, int key) {
  if (fail_metadata_commit(p, n, prot))
    return -1;
  return (int)syscall(SYS_pkey_mprotect, p, n, (long)prot, (long)key);
}
int munmap(void *p, size_t n) {
  if (consume(6)) {
    errno = ENOMEM;
    return -1;
  }
  int result = (int)syscall(SYS_munmap, p, n);
  if (result == 0 && watched_source != NULL &&
      (uintptr_t)watched_source >= (uintptr_t)p &&
      (uintptr_t)watched_source - (uintptr_t)p < n && consume(5)) {
    reused_hole = (void *)syscall(
        SYS_mmap, watched_source, 4096UL, (long)(PROT_READ | PROT_WRITE),
        (long)(MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE), -1L, 0L);
    if (reused_hole != MAP_FAILED)
      *(volatile unsigned char *)reused_hole = 0x7d;
  }
  return result;
}
int madvise(void *p, size_t n, int advice) {
  if (consume(4)) {
    errno = EINVAL;
    return -1;
  }
  return (int)syscall(SYS_madvise, p, n, (long)advice);
}
void *mremap(void *p, size_t old, size_t next, int flags, ...) {
  void *where = NULL;
  if (flags & MREMAP_FIXED) {
    atomic_fetch_add(&fixed_calls, 1);
    va_list args;
    va_start(args, flags);
    where = va_arg(args, void *);
    va_end(args);
  }
  if (consume(13)) {
    /* Linux can remove the destination before a later ENOMEM. Model another
     * mapping claiming that hole before userspace failure cleanup executes. */
    if (syscall(SYS_munmap, where, next) != 0)
      _exit(98);
    reused_hole = (void *)syscall(
        SYS_mmap, where, 4096UL, (long)(PROT_READ | PROT_WRITE),
        (long)(MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE), -1L, 0L);
    if (reused_hole != where)
      _exit(97);
    *(volatile unsigned char *)reused_hole = 0x7d;
    errno = ENOMEM;
    return MAP_FAILED;
  }
  if (consume(12)) {
    errno = EAGAIN;
    return MAP_FAILED;
  }
  return (void *)syscall(SYS_mremap, p, old, next, (long)flags, where);
}
