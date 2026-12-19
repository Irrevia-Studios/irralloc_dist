#ifndef IRRALLOC_H
#define IRRALLOC_H
#if (!defined(__clang__) && !defined(__GNUC__)) || !defined(__linux__) ||      \
    !defined(__x86_64__) || !defined(__LP64__)
#error "irralloc requires Clang or GCC on x86-64 Linux with LP64"
#endif
#ifdef __has_attribute
#define IRRALLOC_HAS_ATTRIBUTE(name) __has_attribute(name)
#else
#define IRRALLOC_HAS_ATTRIBUTE(name) 0
#endif
#ifdef __has_feature
#define IRRALLOC_HAS_FEATURE(name) __has_feature(name)
#else
#define IRRALLOC_HAS_FEATURE(name) 0
#endif
#include <malloc.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#ifdef __cplusplus
#include <new>
#define IRRALLOC_NOEXCEPT noexcept
extern "C" {
#else
#define IRRALLOC_NOEXCEPT
#endif
#define IRRALLOC_PUBLIC __attribute__((visibility("default")))
#if IRRALLOC_HAS_ATTRIBUTE(__alloc_size__)
#define IRRALLOC_ALLOC_SIZE(...) __attribute__((__alloc_size__(__VA_ARGS__)))
#else
#define IRRALLOC_ALLOC_SIZE(...)
#endif
#if IRRALLOC_HAS_ATTRIBUTE(__alloc_align__)
#define IRRALLOC_ALLOC_ALIGN(index) __attribute__((__alloc_align__(index)))
#else
#define IRRALLOC_ALLOC_ALIGN(index)
#endif
#if IRRALLOC_HAS_ATTRIBUTE(__assume_aligned__)
#define IRRALLOC_ASSUME_ALIGNED(bytes)                                         \
  __attribute__((__assume_aligned__(bytes)))
#else
#define IRRALLOC_ASSUME_ALIGNED(bytes)
#endif
#if IRRALLOC_HAS_ATTRIBUTE(__malloc__)
#define IRRALLOC_MALLOC __attribute__((__malloc__))
#else
#define IRRALLOC_MALLOC
#endif
#if IRRALLOC_HAS_ATTRIBUTE(__returns_nonnull__)
#define IRRALLOC_RETURNS_NONNULL __attribute__((__returns_nonnull__))
#else
#define IRRALLOC_RETURNS_NONNULL
#endif
/* Dependent byte bounds use the ABI representation of an ordinary pointer. */
#if IRRALLOC_HAS_FEATURE(bounds_safety) ||                                     \
    IRRALLOC_HAS_FEATURE(bounds_attributes) ||                                 \
    (!defined(__cplusplus) && IRRALLOC_HAS_FEATURE(bounds_safety_attributes))
#define IRRALLOC_SIZED_BY(bytes) __attribute__((__sized_by__(bytes)))
#define IRRALLOC_SIZED_BY_OR_NULL(bytes)                                       \
  __attribute__((__sized_by_or_null__(bytes)))
/* Dependent bounds may be evaluated on the NULL return path. The wider
 * arithmetic keeps integer sanitizers from trapping on rejected requests. */
static const __uint128_t irralloc_bounds_wide_one = 1;
#define IRRALLOC_ARRAY_BYTES(count, size)                                      \
  ((irralloc_bounds_wide_one * (count) * (size)) & SIZE_MAX)
#define IRRALLOC_PAGE_ROUNDED_BYTES(size)                                      \
  ((irralloc_bounds_wide_one * (size) + 4095UL) & ~4095UL)
#endif
#ifndef IRRALLOC_SIZED_BY
#define IRRALLOC_SIZED_BY(bytes)
#define IRRALLOC_SIZED_BY_OR_NULL(bytes)
#endif
#define TYPED_ALLOC_ABI_VERSION 1u
#define TYPED_ALLOC_KNOWN 1u
#define TYPED_ALLOC_CONTAINS_POINTER 2u
struct typed_alloc_descriptor_v1 {
  uint32_t abi_version, flags;
  uint8_t identity[32];
  uint64_t object_size, object_alignment;
  const char *canonical_type;
};
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    irralloc_malloc(size_t size) IRRALLOC_ALLOC_SIZE(1)
        IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_ARRAY_BYTES(count,
                                                                     size))
    irralloc_calloc(size_t count, size_t size) IRRALLOC_ALLOC_SIZE(1, 2)
        IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    irralloc_realloc(void *, size_t size) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ASSUME_ALIGNED(16);
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_ARRAY_BYTES(count,
                                                                     size))
    irralloc_reallocarray(void *, size_t count, size_t size)
        IRRALLOC_ALLOC_SIZE(2, 3) IRRALLOC_ASSUME_ALIGNED(16);
IRRALLOC_PUBLIC void irralloc_free(void *);
/* Manual allocations start with zero extra references. NULL and unmanaged
 * pointers are silent no-ops; managed interiors resolve to their allocation.
 * Callers already own the allocation or a counted reference. The typed argument
 * describes the containing allocation, or an explicitly registered alias.
 * Default retirement retains storage and identity until the final dec.
 * These do not extend C++ object lifetime or synchronize payload access.
 * Unmatched dec warns and retains storage; WARNINGS_ARE_ERRORS makes it fatal.
 * Type mismatches are fatal unless TOLERATE_REFCOUNT_TYPE_MISMATCH is enabled
 * without WARNINGS_ARE_ERRORS. State/version/overflow violations remain fatal.
 */
IRRALLOC_PUBLIC void irralloc_refcount_inc(void *);
IRRALLOC_PUBLIC void irralloc_refcount_dec(void *);
/* Write-once startup choices. Compiler-managed mode applies to new allocations
 * starting with one counted owning reference; final dec or free releases it.
 * Manual mode retains the separate original owner. Destructive retirement and
 * compiler ownership cannot both be enabled. Returns -1/EINVAL/EALREADY or 0.
 */
IRRALLOC_PUBLIC int irralloc_set_compiler_managed(int);
IRRALLOC_PUBLIC int irralloc_set_zero_on_retire(int);
/* Suppresses only printing tolerated interior-reference type mismatches.
 * Does not enable tolerance or bypass warnings-as-errors. Argument is 0/1. */
IRRALLOC_PUBLIC int irralloc_suppress_interior_reference_warning(int);
struct irralloc_refcount_unsafe_token {
  uintptr_t allocation, serial;
};
/* Allocation-wide across threads; accepts live interiors and retained tracked
 * identities. Every allow returns an independent token; compiler cleanup must
 * revoke each token. While allowed, explicit free disregards reference counts.
 * Foreign/NULL returns {0,0}; metadata exhaustion also returns {0,0}/ENOMEM.
 * Tracked duplicate revocation is always fatal. Tokens can be revoked after
 * free. The developer guarantees no later payload use or stale reference
 * operations. */
IRRALLOC_PUBLIC struct irralloc_refcount_unsafe_token
irralloc_refcount_unsafe_allow(void *);
IRRALLOC_PUBLIC void
    irralloc_refcount_unsafe_revoke(struct irralloc_refcount_unsafe_token);
/* Irreversible activation for new allocations. guard_opt_out (0/1) is chosen
 * only here; 0 forces eligible sample attempts, with silent pool fallback.
 * Both choices permanently retire freed addresses and discard physical backing.
 * Repeated activation returns -1/EALREADY. */
IRRALLOC_PUBLIC int irralloc_enable_privileged(int guard_opt_out);
#define IRRALLOC_PRIVILEGED_GUARD_OPT_OUT 1u
#define IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT 2u
/* Same one-time activation. Unknown bits fail with EINVAL. TRUSTED_OPT_OUT
 * forces ordinary diagnostic checks; it does not change an allocation's
 * uncounted lifetime model or disable coverage-driven strict typing. */
IRRALLOC_PUBLIC int irralloc_enable_privileged_with_flags(uint32_t flags);
IRRALLOC_PUBLIC uint32_t irralloc_privileged_flags(void);
struct irralloc_privileged_status {
  uint64_t enabled, guard_opt_out, guard_attempts, guard_fallbacks;
  uint64_t allocated_bytes, retired_bytes, restart_recommended;
};
IRRALLOC_PUBLIC int
irralloc_get_privileged_status(struct irralloc_privileged_status *);
#define IRRALLOC_FAILURE_NONE 0u
#define IRRALLOC_FAILURE_RESOURCE 1u
#define IRRALLOC_FAILURE_CAPACITY 2u
#define IRRALLOC_FAILURE_METADATA 3u
/* Thread-local reason from the last allocation attempt; ENOMEM is unchanged. */
IRRALLOC_PUBLIC uint32_t irralloc_last_allocation_failure(void);
IRRALLOC_PUBLIC void
__typed_alloc_v1_refcount_inc(const struct typed_alloc_descriptor_v1 *, void *);
IRRALLOC_PUBLIC void
__typed_alloc_v1_refcount_dec(const struct typed_alloc_descriptor_v1 *, void *);
IRRALLOC_PUBLIC void irralloc_free_sized(void *, size_t);
IRRALLOC_PUBLIC void irralloc_free_aligned_sized(void *, size_t, size_t);
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    irralloc_aligned_alloc(size_t alignment, size_t size) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ALLOC_ALIGN(1) IRRALLOC_MALLOC;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    irralloc_valloc(size_t size) IRRALLOC_ALLOC_SIZE(1)
        IRRALLOC_ASSUME_ALIGNED(4096) IRRALLOC_MALLOC;
/* The allocation size is the page-rounded request. */
IRRALLOC_PUBLIC void *
    IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_PAGE_ROUNDED_BYTES(size))
        irralloc_pvalloc(size_t size)
            IRRALLOC_ASSUME_ALIGNED(4096) IRRALLOC_MALLOC;
IRRALLOC_PUBLIC int irralloc_posix_memalign(void **, size_t, size_t);
IRRALLOC_PUBLIC size_t irralloc_malloc_usable_size(void *);
IRRALLOC_PUBLIC size_t irralloc_malloc_object_size(const void *);
/* Allocation-base size query. Slab/sample inputs require a retained exact base
 * and report the current requested size through checked metadata. NULL returns
 * 0; uninitialized/unknown or large storage returns SIZE_MAX. Use
 * irralloc_malloc_object_size for checked small-object remaining bytes. */
IRRALLOC_PUBLIC size_t irralloc_malloc_object_size_fast(const void *);
/* Descriptor-bearing queries for coverage-enforced records. Usable-size takes
 * an exact held base; object-size also accepts ordinary usable slab/sample
 * interiors. NULL returns zero. Managed non-NULL input requires readable d.
 * Matching known directed aliases are accepted; the original policy is
 * retained. */
IRRALLOC_PUBLIC size_t __typed_alloc_v1_malloc_usable_size(
    const struct typed_alloc_descriptor_v1 *, const void *);
IRRALLOC_PUBLIC size_t __typed_alloc_v1_malloc_object_size(
    const struct typed_alloc_descriptor_v1 *, const void *);
IRRALLOC_PUBLIC int irralloc_malloc_trim(size_t);
IRRALLOC_PUBLIC int irralloc_mallopt(int, int);
IRRALLOC_PUBLIC void irralloc_malloc_stats(void);
IRRALLOC_PUBLIC struct mallinfo irralloc_mallinfo(void);
IRRALLOC_PUBLIC struct mallinfo2 irralloc_mallinfo2(void);
/* Each XML record is written under the stream lock. FILE callbacks may
 * allocate. They must return normally and preserve the disabled cancellation
 * state used during formatting. The caller's state is restored after the
 * stream unlocks, including when output fails. Buffered success does not
 * guarantee a later flush will succeed. */
IRRALLOC_PUBLIC int irralloc_malloc_info(int, FILE *);
/* Typed allocations record entry API version 1 even for NULL/unknown types.
 * Realloc preserves it. Other nonzero typed entry versions never match;
 * strict generic free/realloc also rejects unknown typed allocations. */
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1_malloc(const struct typed_alloc_descriptor_v1 *,
                            size_t size) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC;
/* Same descriptor/version checks as typed malloc; checked count * size and
 * zero initialization. Zero products return a freeable typed zero allocation;
 * multiplication/size overflow fails with ENOMEM without consuming routing. */
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_ARRAY_BYTES(count,
                                                                     size))
    __typed_alloc_v1_calloc(const struct typed_alloc_descriptor_v1 *,
                            size_t count, size_t size) IRRALLOC_ALLOC_SIZE(2, 3)
        IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC;
/* Same descriptor/version checks as typed malloc. Explicit alignment must be
 * a nonzero power of two; size need not be an alignment multiple. Layout
 * metadata does not replace this explicit allocation alignment. */
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1_aligned_alloc(const struct typed_alloc_descriptor_v1 *,
                                   size_t alignment, size_t size)
        IRRALLOC_ALLOC_SIZE(3) IRRALLOC_ALLOC_ALIGN(2) IRRALLOC_MALLOC;
/* Alignment is a power of two at least sizeof(void *). Output storage must be
 * aligned and writable. Returns EINVAL/ENOMEM on failure, with output and errno
 * unchanged. Successful storage records typed entry version 1. */
IRRALLOC_PUBLIC int
__typed_alloc_v1_posix_memalign(const struct typed_alloc_descriptor_v1 *,
                                void **, size_t, size_t);
/* NULL old allocates with the supplied type. Otherwise every nonzero type must
 * match the recorded identity or an explicitly registered alias. Type 0 may
 * resize any object when realloc checking is off and preserves its identity.
 * With realloc checking on, type 0 only matches an untyped allocation. */
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1_realloc(const struct typed_alloc_descriptor_v1 *, void *,
                             size_t size) IRRALLOC_ALLOC_SIZE(3)
        IRRALLOC_ASSUME_ALIGNED(16);
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_ARRAY_BYTES(count,
                                                                     size))
    __typed_alloc_v1_reallocarray(const struct typed_alloc_descriptor_v1 *,
                                  void *, size_t count, size_t size)
        IRRALLOC_ALLOC_SIZE(3, 4) IRRALLOC_ASSUME_ALIGNED(16);
#define TYPED_ALLOC_CHECK_NONE 0u
#define TYPED_ALLOC_CHECK_FREE 1u
#define TYPED_ALLOC_CHECK_REALLOC 2u
#define TYPED_ALLOC_CHECK_REFCOUNT 4u
#define TYPED_ALLOC_CHECK_ALL 7u
#define TYPED_ALLOC_CHECK_BOTH                                                 \
  (TYPED_ALLOC_CHECK_FREE | TYPED_ALLOC_CHECK_REALLOC)
/* One selection by the original process: any combination of the three bits.
 * Controls the type-0 exception; explicit aliases remain permitted.
 * The first valid call freezes all bits on a read-only shared page. Existing
 * descendants also observe a later selection by the original process. Invalid
 * bits: -1/EINVAL; valid child calls before selection: -1/EPERM; every valid
 * call after selection: -1/EALREADY. Success preserves errno. Children cannot
 * select or relax policy. A new program loaded by exec has its own policy. */
IRRALLOC_PUBLIC int __typed_alloc_v1_set_type_checking(uint32_t);
IRRALLOC_PUBLIC uint32_t __typed_alloc_v1_type_checking(void);
/* Register allocation-type -> supplied-type equivalence. bidirectional is 0
 * or 1; 1 registers both directions atomically. Idempotent, non-transitive and
 * open for the process lifetime, including DSO constructors. Only scalar
 * identities are retained. Applies to free, realloc and reference checks, not
 * entry-version, ownership or geometry checks. Returns 0 or -1/EINVAL/ENOMEM.
 */
IRRALLOC_PUBLIC int
__typed_alloc_v1_allow_alias(const struct typed_alloc_descriptor_v1 *,
                             const struct typed_alloc_descriptor_v1 *, int);
/* Independent compiler/caller assurances about every allocation and alias of
 * one full known identity and typed entry version. BOUNDS covers logical
 * extents and offset/length overflow; LIFETIME covers valid ownership
 * throughout access with every reference accounted for at compile time and no
 * runtime allocator counts; USAGE_COVERAGE accounts for every alias, escape and
 * foreign access and promises instrumented allocator operations. These are
 * caller claims; the allocator supplies no proof-producing compiler. LIFETIME
 * selects uncounted ownership and rejects allocator reference operations.
 * USAGE_COVERAGE requires known typed calls, including descriptor-bearing
 * queries. Complete claims select direct canary sampling; LIFETIME plus
 * coverage selects WAF zero-scan sampling (default 1/10000). Privileged mode
 * honors these unless TRUSTED_OPT_OUT forces the eligible diagnostic checks.
 * Zeroing, adjacent/inactive canaries and other protections retain their
 * contracts. These claims do not establish confidentiality, alignment, language
 * object lifetime or general pointer validity. */
#define TYPED_ALLOC_ACCESS_NONE 0u
#define TYPED_ALLOC_ACCESS_BOUNDS 1u
#define TYPED_ALLOC_ACCESS_LIFETIME 2u
#define TYPED_ALLOC_ACCESS_USAGE_COVERAGE 4u
#define TYPED_ALLOC_ACCESS_ALL 7u
/* Register before the first routed allocation attempt for this record.
 * The claim includes all generations, resized extents and participating
 * aliases. Selection is permanent; repeating the same selection succeeds after
 * use. Different selection: -1/EALREADY; allocation started before selection:
 * -1/EBUSY; unknown identity or invalid mask: -1/EINVAL; metadata exhaustion:
 * -1/ENOMEM. Success preserves errno. Explicit zero also freezes selection.
 * Private-region selection is independent. Fork inherits a private snapshot.
 * Registration cannot retroactively cover an allocation or another record. */
IRRALLOC_PUBLIC int __typed_alloc_v1_register_access_assurances(
    const struct typed_alloc_descriptor_v1 *, uint32_t);
/* Descriptor-free queries reject coverage-enforced records; use checked forms.
 * NULL returns zero. Otherwise requires an exact live base held by its owner
 * or a counted reference. Recovers the original allocation record, including
 * through generic resize and held retirement. Returns its registered bits,
 * or zero for generic/unregistered records. Success preserves errno. */
IRRALLOC_PUBLIC uint32_t __typed_alloc_v1_access_assurances(const void *);
IRRALLOC_PUBLIC uint32_t __typed_alloc_v1_access_assurances_checked(
    const struct typed_alloc_descriptor_v1 *, const void *);
/* All typed slabs are segregated by default with permanent type/entry
 * ownership. This additionally selects a private region before the first
 * allocation attempt. Repeated selection succeeds. Unknown types: EINVAL;
 * ordinary routing already chosen: EBUSY; configured type/address budget
 * exhausted: ENOMEM. No shared fallback. Small classes are reserved lazily;
 * ordinary realloc preserves the selection. */
IRRALLOC_PUBLIC int
__typed_alloc_v1_isolate_type(const struct typed_alloc_descriptor_v1 *);
/* Nonzero identities require a recorded match or explicit alias. NULL or a
 * valid unknown descriptor means type 0, bypassing checks only outside strict
 * mode.
 */
IRRALLOC_PUBLIC void
__typed_alloc_v1_free(const struct typed_alloc_descriptor_v1 *, void *);
/* Same policy as typed free, including the type-0 compatibility exception. */
IRRALLOC_PUBLIC void
__typed_alloc_v1_free_checked(const struct typed_alloc_descriptor_v1 *, void *);
/* Same type/version policy as typed free, plus rounded allocation geometry
 * checks. Pass the original size and, for aligned-sized free, alignment.
 * NULL is a no-op before descriptor or geometry validation. */
IRRALLOC_PUBLIC void
__typed_alloc_v1_free_sized(const struct typed_alloc_descriptor_v1 *, void *,
                            size_t);
IRRALLOC_PUBLIC void
__typed_alloc_v1_free_aligned_sized(const struct typed_alloc_descriptor_v1 *,
                                    void *, size_t, size_t);
/* Select 0 (compatibility) or 1 (strict) once. First valid call returns 0 and
 * preserves errno; every later valid call returns -1/EALREADY, even unchanged.
 * Invalid values return -1/EINVAL without consuming the choice. Selection is
 * shared across fork, including later parent selection, and stored read-only.
 * Only the original process may select it (a child gets EPERM before
 * selection). Strict mode also checks ordinary free/sized-free/C++ delete,
 * whose supplied type is 0. This convenience call freezes the same three-bit
 * policy with realloc and manual reference checking off. */
IRRALLOC_PUBLIC int __typed_alloc_v1_set_strict_free_type_checking(int);
/* Refcount checking is strict when FREE, REALLOC or REFCOUNT is selected.
 * This convenience setter freezes NONE/REFCOUNT using the same root/fork rules.
 */
IRRALLOC_PUBLIC int __typed_alloc_v1_set_strict_refcount_type_checking(int);
/* Held retired storage remains queryable until final reference release.
 * Copies scalar fields; canonical_type is NULL to keep metadata addresses
 * private. */
IRRALLOC_PUBLIC int
__typed_alloc_v1_describe(void *, struct typed_alloc_descriptor_v1 *);
IRRALLOC_PUBLIC int
__typed_alloc_v1_describe_checked(const struct typed_alloc_descriptor_v1 *,
                                  void *, struct typed_alloc_descriptor_v1 *);
/* Required byte count includes NUL. Query with (NULL,0); short buffers
 * untouched. */
IRRALLOC_PUBLIC size_t __typed_alloc_v1_canonical_type(
    void *, char *IRRALLOC_SIZED_BY_OR_NULL(capacity) out, size_t capacity);
IRRALLOC_PUBLIC size_t __typed_alloc_v1_canonical_type_checked(
    const struct typed_alloc_descriptor_v1 *, void *,
    char *IRRALLOC_SIZED_BY_OR_NULL(capacity) out, size_t capacity);
#ifdef __cplusplus
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY(size)
    __typed_alloc_v1__Znwm(const typed_alloc_descriptor_v1 *,
                           size_t size) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC IRRALLOC_RETURNS_NONNULL;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY(size)
    __typed_alloc_v1__Znam(const typed_alloc_descriptor_v1 *,
                           size_t size) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC IRRALLOC_RETURNS_NONNULL;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1__ZnwmRKSt9nothrow_t(const typed_alloc_descriptor_v1 *,
                                         size_t size, const std::nothrow_t &)
        IRRALLOC_ALLOC_SIZE(2) IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1__ZnamRKSt9nothrow_t(const typed_alloc_descriptor_v1 *,
                                         size_t size, const std::nothrow_t &)
        IRRALLOC_ALLOC_SIZE(2) IRRALLOC_ASSUME_ALIGNED(16) IRRALLOC_MALLOC;
#ifdef __cpp_aligned_new
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY(size)
    __typed_alloc_v1__ZnwmSt11align_val_t(const typed_alloc_descriptor_v1 *,
                                          size_t size, std::align_val_t)
        IRRALLOC_ALLOC_SIZE(2)
            IRRALLOC_ALLOC_ALIGN(3) IRRALLOC_MALLOC IRRALLOC_RETURNS_NONNULL;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY(size)
    __typed_alloc_v1__ZnamSt11align_val_t(const typed_alloc_descriptor_v1 *,
                                          size_t size, std::align_val_t)
        IRRALLOC_ALLOC_SIZE(2)
            IRRALLOC_ALLOC_ALIGN(3) IRRALLOC_MALLOC IRRALLOC_RETURNS_NONNULL;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1__ZnwmSt11align_val_tRKSt9nothrow_t(
        const typed_alloc_descriptor_v1 *, size_t size, std::align_val_t,
        const std::nothrow_t &) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ALLOC_ALIGN(3) IRRALLOC_MALLOC;
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(size)
    __typed_alloc_v1__ZnamSt11align_val_tRKSt9nothrow_t(
        const typed_alloc_descriptor_v1 *, size_t size, std::align_val_t,
        const std::nothrow_t &) IRRALLOC_ALLOC_SIZE(2)
        IRRALLOC_ALLOC_ALIGN(3) IRRALLOC_MALLOC;
#endif
/* Descriptor-first counterparts of the global delete ABI. These release raw
 * allocation bases; they do not run destructors or adjust array cookies.
 * Callers/compiler instrumentation supply the allocation's type and preserve
 * normal C++ destruction and allocation-base adjustment. */
IRRALLOC_PUBLIC void __typed_alloc_v1__ZdlPv(const typed_alloc_descriptor_v1 *,
                                             void *) noexcept;
IRRALLOC_PUBLIC void __typed_alloc_v1__ZdaPv(const typed_alloc_descriptor_v1 *,
                                             void *) noexcept;
IRRALLOC_PUBLIC void __typed_alloc_v1__ZdlPvm(const typed_alloc_descriptor_v1 *,
                                              void *, size_t) noexcept;
IRRALLOC_PUBLIC void __typed_alloc_v1__ZdaPvm(const typed_alloc_descriptor_v1 *,
                                              void *, size_t) noexcept;
IRRALLOC_PUBLIC void
__typed_alloc_v1__ZdlPvRKSt9nothrow_t(const typed_alloc_descriptor_v1 *, void *,
                                      const std::nothrow_t &) noexcept;
IRRALLOC_PUBLIC void
__typed_alloc_v1__ZdaPvRKSt9nothrow_t(const typed_alloc_descriptor_v1 *, void *,
                                      const std::nothrow_t &) noexcept;
#ifdef __cpp_aligned_new
IRRALLOC_PUBLIC void
__typed_alloc_v1__ZdlPvSt11align_val_t(const typed_alloc_descriptor_v1 *,
                                       void *, std::align_val_t) noexcept;
IRRALLOC_PUBLIC void
__typed_alloc_v1__ZdaPvSt11align_val_t(const typed_alloc_descriptor_v1 *,
                                       void *, std::align_val_t) noexcept;
IRRALLOC_PUBLIC void
__typed_alloc_v1__ZdlPvmSt11align_val_t(const typed_alloc_descriptor_v1 *,
                                        void *, size_t,
                                        std::align_val_t) noexcept;
IRRALLOC_PUBLIC void
__typed_alloc_v1__ZdaPvmSt11align_val_t(const typed_alloc_descriptor_v1 *,
                                        void *, size_t,
                                        std::align_val_t) noexcept;
IRRALLOC_PUBLIC void __typed_alloc_v1__ZdlPvSt11align_val_tRKSt9nothrow_t(
    const typed_alloc_descriptor_v1 *, void *, std::align_val_t,
    const std::nothrow_t &) noexcept;
IRRALLOC_PUBLIC void __typed_alloc_v1__ZdaPvSt11align_val_tRKSt9nothrow_t(
    const typed_alloc_descriptor_v1 *, void *, std::align_val_t,
    const std::nothrow_t &) noexcept;
#endif
}
static_assert(sizeof(typed_alloc_descriptor_v1) == 64 &&
                  alignof(typed_alloc_descriptor_v1) == 8 &&
                  offsetof(typed_alloc_descriptor_v1, identity) == 8 &&
                  offsetof(typed_alloc_descriptor_v1, object_size) == 40 &&
                  offsetof(typed_alloc_descriptor_v1, canonical_type) == 56,
              "descriptor ABI");
static_assert(sizeof(irralloc_refcount_unsafe_token) == 16 &&
                  alignof(irralloc_refcount_unsafe_token) == 8,
              "unsafe token ABI");
static_assert(sizeof(irralloc_privileged_status) == 56 &&
                  alignof(irralloc_privileged_status) == 8,
              "privileged status ABI");
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(struct typed_alloc_descriptor_v1) == 64 &&
                   _Alignof(struct typed_alloc_descriptor_v1) == 8 &&
                   offsetof(struct typed_alloc_descriptor_v1, identity) == 8 &&
                   offsetof(struct typed_alloc_descriptor_v1, object_size) ==
                       40 &&
                   offsetof(struct typed_alloc_descriptor_v1, canonical_type) ==
                       56,
               "descriptor ABI");
_Static_assert(sizeof(struct irralloc_refcount_unsafe_token) == 16 &&
                   _Alignof(struct irralloc_refcount_unsafe_token) == 8,
               "unsafe token ABI");
_Static_assert(sizeof(struct irralloc_privileged_status) == 56 &&
                   _Alignof(struct irralloc_privileged_status) == 8,
               "privileged status ABI");
#endif
#undef IRRALLOC_HAS_FEATURE
#undef IRRALLOC_HAS_ATTRIBUTE
#undef IRRALLOC_ALLOC_ALIGN
#undef IRRALLOC_ALLOC_SIZE
#undef IRRALLOC_ASSUME_ALIGNED
#undef IRRALLOC_MALLOC
#undef IRRALLOC_RETURNS_NONNULL
#endif
