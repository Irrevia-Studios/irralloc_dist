#define _GNU_SOURCE
#include "irralloc.h"
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <linux/magic.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/random.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define SIGNATURE(name, ...)                                                   \
  _Static_assert(_Generic(&name, __VA_ARGS__: 1, default: 0), #name " ABI")
SIGNATURE(mmap, void *(*)(void *, size_t, int, int, int, off_t));
SIGNATURE(mprotect, int (*)(void *, size_t, int));
SIGNATURE(munmap, int (*)(void *, size_t));
SIGNATURE(madvise, int (*)(void *, size_t, int));
SIGNATURE(getrandom, ssize_t (*)(void *, size_t, unsigned int));
SIGNATURE(write, ssize_t (*)(int, const void *, size_t));
SIGNATURE(syscall, long (*)(long, ...));
SIGNATURE(sysconf, long (*)(int));
SIGNATURE(clock_gettime, int (*)(clockid_t, struct timespec *));
SIGNATURE(pthread_atfork,
          int (*)(void (*)(void), void (*)(void), void (*)(void)));
SIGNATURE(pthread_setcancelstate, int (*)(int, int *));
SIGNATURE(fwrite, size_t (*)(const void *, size_t, size_t, FILE *));
SIGNATURE(pkey_alloc, int (*)(unsigned int, unsigned int));
SIGNATURE(pkey_free, int (*)(int));
SIGNATURE(pkey_mprotect, int (*)(void *, size_t, int, int));
SIGNATURE(pkey_set, int (*)(int, unsigned int));
SIGNATURE(prctl, int (*)(int, ...));
SIGNATURE(abort, void (*)(void));
SIGNATURE(__errno_location, int *(*)(void));
SIGNATURE(memcpy, void *(*)(void *, const void *, size_t));
SIGNATURE(memset, void *(*)(void *, int, size_t));
_Static_assert(CHAR_BIT == 8 && sizeof(int) == 4 && sizeof(unsigned) == 4 &&
                   sizeof(long) == 8 && sizeof(void *) == 8 &&
                   sizeof(size_t) == 8 && sizeof(ssize_t) == 8 &&
                   sizeof(off_t) == 8 && sizeof(time_t) == 8 &&
                   sizeof(clockid_t) == 4,
               "Linux x86-64 LP64 scalar ABI");
_Static_assert(sizeof(struct timespec) == 16 &&
                   _Alignof(struct timespec) == 8 &&
                   offsetof(struct timespec, tv_nsec) == 8,
               "native clock buffer layout");
_Static_assert(
    sizeof(struct statfs) <= 128 && _Alignof(struct statfs) <= _Alignof(long) &&
        offsetof(struct statfs, f_type) == 0 &&
        sizeof(((struct statfs *)0)->f_type) == 8,
    "raw fstatfs buffer covers the native structure and magic field");
_Static_assert(sizeof(struct mallinfo) == 40 &&
                   sizeof(struct mallinfo2) == 80 &&
                   offsetof(struct mallinfo2, keepcost) == 72,
               "native statistics result layout");
_Static_assert(
    offsetof(struct typed_alloc_descriptor_v1, identity) == 8 &&
        offsetof(struct typed_alloc_descriptor_v1, object_size) == 40 &&
        offsetof(struct typed_alloc_descriptor_v1, object_alignment) == 48 &&
        offsetof(struct typed_alloc_descriptor_v1, canonical_type) == 56 &&
        offsetof(struct irralloc_refcount_unsafe_token, serial) == 8 &&
        offsetof(struct irralloc_privileged_status, restart_recommended) == 48,
    "public record field offsets");
_Static_assert(_SC_PAGESIZE == 30 && CLOCK_MONOTONIC == 1 && PROT_NONE == 0 &&
                   (PROT_READ | PROT_WRITE) == 3 &&
                   (MAP_PRIVATE | MAP_ANONYMOUS) == 0x22 && MAP_SHARED == 1 &&
                   PKEY_DISABLE_ACCESS == 1,
               "OS interface selectors");
_Static_assert(AT_FDCWD == -100 && O_RDONLY == 0 &&
                   (O_CLOEXEC | O_NOFOLLOW) == 0xa0000 &&
                   PROC_SUPER_MAGIC == 0x9fa0,
               "proc marker open and filesystem selectors");
_Static_assert(SYS_read == 0 && SYS_write == 1 && SYS_close == 3 &&
                   SYS_getpid == 39 && SYS_fcntl == 72 && SYS_ftruncate == 77 &&
                   SYS_futex == 202 && SYS_fstatfs == 138 &&
                   SYS_clock_gettime == 228 && SYS_openat == 257 &&
                   SYS_memfd_create == 319 && SYS_getrandom == 318,
               "native syscall selectors");
int main(void) { return 0; }
