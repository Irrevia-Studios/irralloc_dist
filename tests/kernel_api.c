/* Compile against userspace headers exported from the selected kernel source.
 * This verifies interface definitions, not the running kernel's enforcement. */
#include <asm/statfs.h>
#include <asm/unistd.h>
#include <linux/fcntl.h>
#include <linux/futex.h>
#include <linux/magic.h>
#include <linux/memfd.h>
#include <linux/mman.h>
#include <linux/prctl.h>
#include <linux/time.h>
#include <linux/time_types.h>
#include <linux/version.h>
#include <stddef.h>

_Static_assert(LINUX_VERSION_CODE == TEST_KERNEL_VERSION,
               "headers must match the selected source version");
_Static_assert(__NR_read == 0 && __NR_write == 1 && __NR_close == 3 &&
                   __NR_getpid == 39 && __NR_fcntl == 72 &&
                   __NR_ftruncate == 77 && __NR_fstatfs == 138 &&
                   __NR_futex == 202 && __NR_clock_gettime == 228 &&
                   __NR_openat == 257 && __NR_getrandom == 318 &&
                   __NR_memfd_create == 319,
               "allocator x86-64 syscall numbers");
_Static_assert(AT_FDCWD == -100 && O_RDONLY == 0 &&
                   (O_CLOEXEC | O_NOFOLLOW) == 0xa0000 &&
                   PROC_SUPER_MAGIC == 0x9fa0,
               "proc marker selectors");
_Static_assert(PROT_NONE == 0 && (PROT_READ | PROT_WRITE) == 3 &&
                   (MAP_PRIVATE | MAP_ANONYMOUS) == 0x22 && MAP_SHARED == 1 &&
                   PKEY_DISABLE_ACCESS == 1,
               "mapping and protection selectors");
_Static_assert(MFD_CLOEXEC == 1 && MFD_ALLOW_SEALING == 2 &&
                   MFD_NOEXEC_SEAL == 8 && F_GET_SEALS == 1034 &&
                   F_ADD_SEALS == 1033 && F_SEAL_EXEC == 0x20 &&
                   (F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW) == 7 &&
                   (F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW |
                    F_SEAL_FUTURE_WRITE) == 0x17,
               "policy-file creation and sealing selectors");
_Static_assert(MADV_DONTNEED == 4 && MADV_DONTFORK == 10 &&
                   MADV_WIPEONFORK == 18 && MADV_DONTNEED_LOCKED == 24 &&
                   MADV_GUARD_INSTALL == 102 && PR_SET_VMA == 0x53564d41 &&
                   PR_SET_VMA_ANON_NAME == 0,
               "mapping advice and naming selectors");
_Static_assert(FUTEX_WAIT_PRIVATE == 128 && FUTEX_WAKE_PRIVATE == 129 &&
                   sizeof(__u32) == 4 && _Alignof(__u32) == 4,
               "private futex operation and word layout");
_Static_assert(CLOCK_MONOTONIC == 1 && sizeof(struct __kernel_timespec) == 16 &&
                   _Alignof(struct __kernel_timespec) == 8 &&
                   offsetof(struct __kernel_timespec, tv_nsec) == 8,
               "monotonic clock selector and result layout");
_Static_assert(sizeof(struct statfs) <= 128 && _Alignof(struct statfs) <= 8 &&
                   offsetof(struct statfs, f_type) == 0 &&
                   sizeof(((struct statfs *)0)->f_type) == 8,
               "fstatfs result fits the allocator's aligned buffer");
int main(void) { return 0; }
