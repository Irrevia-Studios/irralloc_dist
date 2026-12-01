#define _GNU_SOURCE
#include "irralloc.h"
#include <errno.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>
static atomic_int pkey_attempts, guard_attempts;
static atomic_int fail_metadata, fail_ordinary;
static _Atomic(void *) resize_target;
static atomic_int resize_mode;
static atomic_int fail_mapping;
int fixture_pkey_attempts(void) { return atomic_load(&pkey_attempts); }
int fixture_guard_attempts(void) { return atomic_load(&guard_attempts); }
void fixture_resize_arm(void *p, int mode) {
  atomic_store(&resize_target, p);
  if (mode == 3)
    atomic_store(&fail_mapping, 2);
  else
    atomic_store(&resize_mode, mode);
}
void fixture_metadata_fail(int mode) { atomic_store(&fail_metadata, mode); }
int pkey_alloc(unsigned flags, unsigned rights) {
  (void)flags;
  (void)rights;
  const char *mode = getenv("FIXTURE_PROTECTION");
  if (mode && mode[0] == 'k')
    return 1;
  errno = ENOSYS;
  return -1;
}
int pkey_mprotect(void *p, size_t n, int prot, int key) {
  (void)p;
  (void)n;
  (void)prot;
  (void)key;
  atomic_fetch_add(&pkey_attempts, 1);
  atomic_store(&fail_ordinary, atomic_exchange(&fail_metadata, 0));
  errno = EPERM;
  return -1;
}
int pkey_set(int key, unsigned rights) {
  (void)key;
  (void)rights;
  return 0;
}
int mprotect(void *p, size_t n, int prot) {
  if (prot == (PROT_READ | PROT_WRITE)) {
    int mode = atomic_exchange(&fail_ordinary, 0);
    if (mode) {
      errno = mode == 1 ? ENOMEM : EPERM;
      return -1;
    }
  }
  return (int)syscall(SYS_mprotect, p, n, (long)prot);
}
int madvise(void *p, size_t n, int advice) {
  if (advice == 102) {
    atomic_fetch_add(&guard_attempts, 1);
    const char *mode = getenv("FIXTURE_PROTECTION");
    if (mode && mode[0] == 'g') {
      errno = EINVAL;
      return -1;
    }
  }
  return (int)syscall(SYS_madvise, p, n, (long)advice);
}
void *mmap(void *p, size_t n, int prot, int flags, int fd, off_t off) {
  if (atomic_load(&fail_mapping)) {
    atomic_fetch_sub(&fail_mapping, 1);
    errno = ENOMEM;
    return MAP_FAILED;
  }
  int mode = atomic_exchange(&resize_mode, 0);
  if (mode) {
    void *target = atomic_load(&resize_target);
    if (mode == 4) {
      struct typed_alloc_descriptor_v1 descriptor;
      if (irralloc_malloc_usable_size(target) < 500 ||
          __typed_alloc_v1_describe(target, &descriptor) != 0)
        abort();
    } else if (mode == 1)
      irralloc_free(target);
    else
      (void)irralloc_realloc(target, 17);
  }
  return (void *)syscall(SYS_mmap, p, n, (long)prot, (long)flags, (long)fd,
                         off);
}
