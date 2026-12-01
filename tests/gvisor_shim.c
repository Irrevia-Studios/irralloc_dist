#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static atomic_int marker_fd = -1, policy_fd = -1, purge_calls;
static atomic_int clock_calls, pkey_protect_calls;
int fixture_gvisor_purges(void);
int fixture_gvisor_purges(void) { return atomic_load(&purge_calls); }
int fixture_gvisor_clocks(void);
int fixture_gvisor_clocks(void) { return atomic_load(&clock_calls); }
int fixture_gvisor_pkey_protects(void);
int fixture_gvisor_pkey_protects(void) {
  return atomic_load(&pkey_protect_calls);
}
static const char *mode(void) {
  const char *value = getenv("IRRALLOC_TEST_GVISOR");
  return value ? value : "native";
}
static int selected(const char *feature) {
  return strcmp(mode(), feature) == 0 || strcmp(mode(), "all") == 0 ||
         strcmp(mode(), "no-marker") == 0 || strcmp(mode(), "wrong-fs") == 0 ||
         strcmp(mode(), "wrong-content") == 0;
}
/* Test-only Linux x86-64 forwarding, like bootstrap_shim.c. Production calls
 * provide all six native-width operands. Do not reuse this ABI shim elsewhere.
 */
static long forward(long number, unsigned long a1, unsigned long a2,
                    unsigned long a3, unsigned long a4, unsigned long a5,
                    unsigned long a6) {
  register unsigned long fourth __asm__("r10") = a4;
  register unsigned long fifth __asm__("r8") = a5;
  register unsigned long sixth __asm__("r9") = a6;
  long result;
  __asm__ volatile("syscall"
                   : "=a"(result)
                   : "a"(number), "D"(a1), "S"(a2), "d"(a3), "r"(fourth),
                     "r"(fifth), "r"(sixth)
                   : "rcx", "r11", "cc", "memory");
  if ((unsigned long)result >= (unsigned long)-4095L) {
    errno = (int)-result;
    return -1;
  }
  return result;
}
long fixture_gvisor_syscall(long, unsigned long, unsigned long, unsigned long,
                            unsigned long, unsigned long,
                            unsigned long) __asm__("syscall");
long fixture_gvisor_syscall(long number, unsigned long a1, unsigned long a2,
                            unsigned long a3, unsigned long a4,
                            unsigned long a5, unsigned long a6) {
  if (number == SYS_openat &&
      strcmp((const char *)a2, "/proc/gvisor/kernel_is_gvisor") == 0) {
    if (strcmp(mode(), "native") == 0 || strcmp(mode(), "no-marker") == 0) {
      errno = ENOENT;
      return -1;
    }
    long fd = forward(SYS_openat, (unsigned long)AT_FDCWD,
                      (unsigned long)"/dev/null", a3, 0, 0, 0);
    atomic_store(&marker_fd, (int)fd);
    return fd;
  }
  if ((long)a1 == atomic_load(&marker_fd)) {
    if (number == SYS_fstatfs) {
      long magic = strcmp(mode(), "wrong-fs") == 0 ? 0 : 0x9fa0;
      memcpy((void *)a2, &magic, sizeof(magic));
      return 0;
    }
    if (number == SYS_read) {
      const char *text =
          strcmp(mode(), "wrong-content") == 0 ? "wrong!\n" : "gvisor\n";
      if (a3 < 7) {
        errno = EINVAL;
        return -1;
      }
      memcpy((void *)a2, text, 7);
      return 7;
    }
    if (number == SYS_close)
      atomic_store(&marker_fd, -1);
  }
  if (number == SYS_memfd_create) {
    if (selected("noexec") && (a2 & 8UL)) {
      errno = EINVAL;
      return -1;
    }
    long fd = forward(number, a1, a2, a3, a4, a5, a6);
    atomic_store(&policy_fd, (int)fd);
    return fd;
  }
  if (number == SYS_fcntl && (long)a1 == atomic_load(&policy_fd) &&
      a2 == 1033) {
    if (strcmp(mode(), "future-reject") == 0 && (a3 & 0x10UL)) {
      errno = EINVAL;
      return -1;
    }
    if (selected("future"))
      a3 &= ~0x10UL; /* Accepted seal bit without writable-map enforcement. */
  }
  return forward(number, a1, a2, a3, a4, a5, a6);
}
int madvise(void *p, size_t n, int advice) {
  if (advice == 18 && strcmp(mode(), "error") == 0) {
    errno = EPERM;
    return -1;
  }
  if ((advice == 18 && selected("wipe")) ||
      (advice == 24 && selected("purge"))) {
    errno = EINVAL;
    return -1;
  }
  if (advice == MADV_DONTNEED)
    atomic_fetch_add(&purge_calls, 1);
  return (int)forward(SYS_madvise, (unsigned long)p, n, (unsigned long)advice,
                      0, 0, 0);
}
int pkey_alloc(unsigned flags, unsigned rights) {
  (void)flags;
  (void)rights;
  errno = ENOSYS;
  return -1;
}
int pkey_mprotect(void *p, size_t n, int prot, int key) {
  (void)p;
  (void)n;
  (void)prot;
  (void)key;
  atomic_fetch_add(&pkey_protect_calls, 1);
  errno = ENOSYS;
  return -1;
}
int clock_gettime(clockid_t clock, struct timespec *time) {
  const char *selection = getenv("IRRALLOC_TEST_CLOCK");
  int call = atomic_fetch_add(&clock_calls, 1);
  if (!selection || strcmp(selection, "fallback") == 0)
    return (int)forward(SYS_clock_gettime, (unsigned long)clock,
                        (unsigned long)time, 0, 0, 0, 0);
  if (clock != CLOCK_MONOTONIC || strcmp(selection, "error") == 0 ||
      (call != 0 && strcmp(selection, "status-error") == 0)) {
    /* Model the libc boundary: a vDSO/syscall error is -1 plus errno. */
    errno = EIO;
    return -1;
  }
  time->tv_sec =
      strcmp(selection, "negative") == 0 ||
              (call != 0 && strcmp(selection, "status-negative") == 0)
          ? -1
          : 1000;
  time->tv_nsec = 123456789;
  return 0;
}
