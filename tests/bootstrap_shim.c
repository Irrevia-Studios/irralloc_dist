#define _GNU_SOURCE
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static atomic_int fired, seed_calls, private_maps, entered;
static pthread_t worker;
static void (*original_prepare)(void);
static const char *phase(void) {
  const char *value = getenv("FIXTURE_BOOTSTRAP_PHASE");
  return value ? value : "";
}
static void child_work(void) {
  alarm(10);
  void *p = irralloc_malloc(37);
  assert(p);
  memset(p, 0x57, 37);
  assert(__typed_alloc_v1_set_type_checking(0) == -1 && errno == EPERM);
  assert(__typed_alloc_v1_type_checking() == 0);
  irralloc_free(p);
  _exit(0);
}
static void fork_and_wait(void) {
  pid_t child = fork();
  assert(child >= 0);
  if (!child)
    child_work();
  int status;
  assert(waitpid(child, &status, 0) == child);
  assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
}
/* This x86-64-only fixture intercepts the syscall ABI's seven integer-class
 * slots. Every allocator call and the mmap shim below supplies all six
 * operands. Forward directly to the kernel: resolving a libc symbol here could
 * allocate while the allocator is still constructing its first RNG/state.
 */
long fixture_syscall(long number, unsigned long a1, unsigned long a2,
                     unsigned long a3, unsigned long a4, unsigned long a5,
                     unsigned long a6) __asm__("syscall");
long fixture_syscall(long number, unsigned long a1, unsigned long a2,
                     unsigned long a3, unsigned long a4, unsigned long a5,
                     unsigned long a6) {
  if (number == SYS_getrandom && a2 == 40 &&
      atomic_fetch_add(&seed_calls, 1) == 1 &&
      strcmp(phase(), "cold-seed") == 0 && !atomic_exchange(&fired, 1))
    fork_and_wait();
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
void *mmap(void *p, size_t n, int prot, int flags, int fd, off_t off) {
  if (prot == PROT_NONE && (flags & MAP_TYPE) == MAP_PRIVATE &&
      atomic_fetch_add(&private_maps, 1) == 1 &&
      strcmp(phase(), "cold-map") == 0 && !atomic_exchange(&fired, 1))
    fork_and_wait();
  return (void *)syscall(SYS_mmap, p, n, (long)prot, (long)flags, (long)fd,
                         off);
}
/* Before policy publication, fork has no allocator handlers to run. A writer
 * excluded from fork leaves a hole that belongs to any new child mapping,
 * even though the initializer's pending addresses were copied into the child.
 */
int madvise(void *p, size_t n, int advice) {
  int result = (int)syscall(SYS_madvise, p, n, (long)advice, 0UL, 0UL, 0UL);
  if (result == 0 && advice == MADV_DONTFORK &&
      strcmp(phase(), "policy-writer") == 0 && !atomic_exchange(&fired, 1)) {
    pid_t child = fork();
    if (child < 0)
      _exit(90);
    if (!child) {
      alarm(10);
      void *replacement =
          mmap(p, n, PROT_READ | PROT_WRITE,
               MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
      if (replacement != p)
        _exit(91);
      *(volatile unsigned char *)replacement = 0x57;
      void *allocation = irralloc_malloc(37);
      if (!allocation)
        _exit(92);
      irralloc_free(allocation);
      unsigned char resident;
      if (mincore(replacement, 4096, &resident) != 0)
        _exit(93);
      if (*(volatile unsigned char *)replacement != 0x57)
        _exit(94);
      _exit(0);
    }
    int status;
    /* Assertions can take libc locks before its constructors have returned.
     * Use numeric exit failures for this deliberately early fork regression. */
    if (waitpid(child, &status, 0) != child || !WIFEXITED(status) ||
        WEXITSTATUS(status) != 0)
      _exit(95);
  }
  return result;
}
static void prepare(void) {
  atomic_store(&entered, 1);
  original_prepare();
}
static void *fork_worker(void *unused) {
  (void)unused;
  fork_and_wait();
  return NULL;
}
int __register_atfork(void (*before)(void), void (*parent)(void),
                      void (*child)(void), void *dso) {
  int (*real)(void (*)(void), void (*)(void), void (*)(void), void *);
  void *symbol = dlsym(RTLD_NEXT, "__register_atfork");
  assert(symbol);
  memcpy(&real, &symbol, sizeof(real));
  if (strcmp(phase(), "registered") != 0 || atomic_exchange(&fired, 1))
    return real(before, parent, child, dso);
  original_prepare = before;
  int result = real(prepare, parent, child, dso);
  assert(result == 0);
  assert(pthread_create(&worker, NULL, fork_worker, NULL) == 0);
  /* The allocator's INIT gate is still held here. Let its real prepare handler
   * enter, then return so initialization can finish and release that gate. */
  while (!atomic_load(&entered))
    sched_yield();
  return result;
}
void fixture_bootstrap_finish(void) {
  assert(atomic_load(&fired));
  if (strcmp(phase(), "registered") == 0)
    assert(pthread_join(worker, NULL) == 0);
}
