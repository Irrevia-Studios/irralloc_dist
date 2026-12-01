#define _GNU_SOURCE
#include "fixture_number.h"
#include "irralloc.h"
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static void wait_success(pid_t child) {
  int status;
  assert(waitpid(child, &status, 0) == child);
  assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
}
static void exchange(int fd, int send) {
  char byte = 0;
  assert((send ? write(fd, &byte, 1) : read(fd, &byte, 1)) == 1);
}
static void check_enforcement(unsigned mask, unsigned operation) {
  pid_t child = fork();
  assert(child >= 0);
  if (!child) {
    struct typed_alloc_descriptor_v1 d = {.abi_version = 1,
                                          .flags = TYPED_ALLOC_KNOWN,
                                          .object_size = 4,
                                          .object_alignment = 4,
                                          .canonical_type = "fork-policy-int"};
    d.identity[0] = 1;
    void *p = __typed_alloc_v1_malloc(&d, 37);
    assert(p);
    if (operation == TYPED_ALLOC_CHECK_FREE)
      irralloc_free(p);
    else {
      p = irralloc_realloc(p, 300001);
      assert(p);
      __typed_alloc_v1_free(&d, p);
    }
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child);
  if (mask & operation)
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGABRT);
  else
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
}
static void descendant(int ready, int release, unsigned mask) {
  alarm(15);
  for (unsigned next = 0; next < 4; ++next) {
    errno = EDOM;
    assert(__typed_alloc_v1_set_type_checking(next) == -1 && errno == EPERM);
  }
  assert(__typed_alloc_v1_set_strict_free_type_checking(0) == -1 &&
         errno == EPERM);
  assert(__typed_alloc_v1_set_type_checking(8) == -1 && errno == EINVAL);
  assert(__typed_alloc_v1_type_checking() == 0);
  exchange(ready, 1);
  exchange(release, 0);
  assert(__typed_alloc_v1_type_checking() == mask);
  for (unsigned next = 0; next < 4; ++next)
    assert(__typed_alloc_v1_set_type_checking(next) == -1 && errno == EALREADY);
  check_enforcement(mask, TYPED_ALLOC_CHECK_FREE);
  check_enforcement(mask, TYPED_ALLOC_CHECK_REALLOC);
  _exit(0);
}
int main(int argc, char **argv) {
  assert(argc >= 2);
  alarm(20);
  if (strcmp(argv[1], "readonly") == 0 || strcmp(argv[1], "descriptor") == 0 ||
      strcmp(argv[1], "capabilities") == 0 ||
      strcmp(argv[1], "pid-collision") == 0) {
    assert(argc == 3);
    uintptr_t offset = (uintptr_t)fixture_number(argv[2], 16, UINTPTR_MAX);
    void *symbol = dlsym(RTLD_DEFAULT, "__typed_alloc_v1_set_type_checking");
    assert(symbol);
    Dl_info info;
    assert(dladdr(symbol, &info));
    assert(offset <= UINTPTR_MAX - (uintptr_t)info.dli_fbase);
    void *descriptor = (void *)((uintptr_t)info.dli_fbase + offset);
    void *shared;
    memcpy(&shared, (unsigned char *)descriptor + TEST_POLICY_SHARED,
           sizeof(shared));
    if (strcmp(argv[1], "pid-collision") == 0) {
      /* Simulate equal numeric PIDs without requiring PID-namespace privileges.
       * Raw fork also verifies the kernel clears authority without callbacks.
       */
      assert(irralloc_malloc(37));
      pid_t child = (pid_t)syscall(SYS_fork);
      assert(child >= 0);
      if (!child) {
        assert(mprotect(descriptor, 4096, PROT_READ | PROT_WRITE) == 0);
        uint32_t pid = (uint32_t)getpid();
        memcpy((unsigned char *)descriptor + TEST_POLICY_OWNER, &pid,
               sizeof(pid));
        assert(mprotect(descriptor, 4096, PROT_READ) == 0);
        assert(__typed_alloc_v1_set_type_checking(0) == -1 && errno == EPERM);
        _exit(0);
      }
      wait_success(child);
      assert(__typed_alloc_v1_set_type_checking(0) == 0);
      return 0;
    }
    if (strcmp(argv[1], "capabilities") == 0) {
      void *writer;
      memcpy(&writer, (unsigned char *)descriptor + TEST_POLICY_WRITER,
             sizeof(writer));
      assert(mprotect(shared, 4096, PROT_READ | PROT_WRITE) == -1 &&
             errno == EACCES);
      int ready[2], release[2];
      assert(pipe(ready) == 0 && pipe(release) == 0);
      pid_t child = fork();
      assert(child >= 0);
      if (!child) {
        unsigned char residency;
        assert(mincore(writer, 4096, &residency) == -1 && errno == ENOMEM);
        assert(mprotect(shared, 4096, PROT_READ | PROT_WRITE) == -1 &&
               errno == EACCES);
        exchange(ready[1], 1);
        exchange(release[0], 0);
        assert(__typed_alloc_v1_type_checking() == TYPED_ALLOC_CHECK_BOTH);
        assert(mprotect(shared, 4096, PROT_READ | PROT_WRITE) == -1 &&
               errno == EACCES);
        assert(__typed_alloc_v1_set_type_checking(0) == -1 &&
               errno == EALREADY);
        _exit(0);
      }
      exchange(ready[0], 0);
      assert(__typed_alloc_v1_set_type_checking(TYPED_ALLOC_CHECK_BOTH) == 0);
      exchange(release[1], 1);
      wait_success(child);
      return 0;
    }
    pid_t child = fork();
    assert(child >= 0);
    if (!child) {
      volatile unsigned char *page =
          strcmp(argv[1], "readonly") == 0 ? shared : descriptor;
      unsigned char value = *page;
      *page = value;
      _exit(99);
    }
    int status;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGSEGV);
    return 0;
  }
  unsigned mask = (unsigned)fixture_number(argv[1], 10, 3);
  assert(__typed_alloc_v1_type_checking() == 0);
  int ready[2], release[2];
  assert(pipe(ready) == 0 && pipe(release) == 0);
  pid_t child = fork();
  assert(child >= 0);
  if (!child) {
    pid_t grandchild = fork();
    assert(grandchild >= 0);
    if (!grandchild)
      descendant(ready[1], release[0], mask);
    /* The grandchild reports readiness first; preserve its status before exit.
     */
    for (unsigned next = 0; next < 4; ++next)
      assert(__typed_alloc_v1_set_type_checking(next) == -1 && errno == EPERM);
    exchange(ready[1], 1);
    exchange(release[0], 0);
    assert(__typed_alloc_v1_type_checking() == mask);
    assert(__typed_alloc_v1_set_type_checking(0) == -1 && errno == EALREADY);
    wait_success(grandchild);
    _exit(0);
  }
  exchange(ready[0], 0);
  exchange(ready[0], 0);
  errno = EDOM;
  assert(__typed_alloc_v1_set_type_checking(mask) == 0 && errno == EDOM);
  exchange(release[1], 1);
  exchange(release[1], 1);
  wait_success(child);
  assert(__typed_alloc_v1_type_checking() == mask);
  assert(__typed_alloc_v1_set_type_checking(0) == -1 && errno == EALREADY);
  return 0;
}
