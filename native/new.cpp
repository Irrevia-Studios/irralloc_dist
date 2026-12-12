/* Newly authored C++ ABI/exception adapter; allocation and ownership live in
 * Rust. */
#include "irralloc.h"
#ifndef CONFIG_CXX_ALLOCATOR
#define CONFIG_CXX_ALLOCATOR 1
#endif
namespace {
class AllocationFailure final : public std::bad_alloc {
public:
  const char *what() const noexcept override {
    return "[irralloc] C++ allocation failed";
  }
};
} // namespace
extern "C" void irralloc_free_aligned(void *, size_t);
extern "C" void irralloc_typed_free_aligned(const typed_alloc_descriptor_v1 *,
                                            void *, size_t);
/* A registered handler can live in arbitrary, non-CFI-instrumented application
 * code. This one external callback boundary cannot use closed-world CFI-icall.
 * Its instrumentation policy can also differ from this DSO's function
 * sanitizer policy. Exempt only this external call from both checks; the
 * registered handler still has to satisfy std::new_handler's C++ contract.
 * Default ELF or public LTO type visibility does not remove the icall check;
 * tests/cfi_handler.cpp and hardening_probes.py exercise that DSO boundary.
 */
__attribute__((no_sanitize("cfi-icall", "function"))) static void
invoke_handler(std::new_handler handler) {
  handler();
}
__attribute__((alloc_size(2), alloc_align(3), malloc,
               returns_nonnull)) static void *
IRRALLOC_SIZED_BY(n) allocate(const typed_alloc_descriptor_v1 *type, size_t n,
                              size_t alignment, bool typed = false) {
  for (;;) {
    void *p = typed ? __typed_alloc_v1_aligned_alloc(type, alignment, n)
                    : irralloc_aligned_alloc(alignment, n);
    if (p)
      return p;
    auto handler = std::get_new_handler();
    if (!handler)
      throw AllocationFailure();
    invoke_handler(handler);
  }
}
__attribute__((alloc_size(2), alloc_align(3), malloc)) static void *
IRRALLOC_SIZED_BY_OR_NULL(n)
    allocate_nothrow(const typed_alloc_descriptor_v1 *type, size_t n,
                     size_t alignment, bool typed = false) noexcept {
  try {
    return allocate(type, n, alignment, typed);
  } catch (...) {
    return nullptr;
  }
}
#if CONFIG_CXX_ALLOCATOR
IRRALLOC_PUBLIC void *operator new(size_t n) {
  return allocate(nullptr, n, 16);
}
IRRALLOC_PUBLIC void *operator new[](size_t n) {
  return allocate(nullptr, n, 16);
}
IRRALLOC_PUBLIC void *operator new(size_t n, const std::nothrow_t &) noexcept {
  return allocate_nothrow(nullptr, n, 16);
}
IRRALLOC_PUBLIC void *operator new[](size_t n,
                                     const std::nothrow_t &) noexcept {
  return allocate_nothrow(nullptr, n, 16);
}
IRRALLOC_PUBLIC void *operator new(size_t n, std::align_val_t a) {
  return allocate(nullptr, n, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void *operator new[](size_t n, std::align_val_t a) {
  return allocate(nullptr, n, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void *operator new(size_t n, std::align_val_t a,
                                   const std::nothrow_t &) noexcept {
  return allocate_nothrow(nullptr, n, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void *operator new[](size_t n, std::align_val_t a,
                                     const std::nothrow_t &) noexcept {
  return allocate_nothrow(nullptr, n, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void operator delete(void *p) noexcept { irralloc_free(p); }
IRRALLOC_PUBLIC void operator delete[](void *p) noexcept { irralloc_free(p); }
IRRALLOC_PUBLIC void operator delete(void *p, size_t n) noexcept {
  irralloc_free_sized(p, n);
}
IRRALLOC_PUBLIC void operator delete[](void *p, size_t n) noexcept {
  irralloc_free_sized(p, n);
}
IRRALLOC_PUBLIC void operator delete(void *p, const std::nothrow_t &) noexcept {
  irralloc_free(p);
}
IRRALLOC_PUBLIC void operator delete[](void *p,
                                       const std::nothrow_t &) noexcept {
  irralloc_free(p);
}
IRRALLOC_PUBLIC void operator delete(void *p, std::align_val_t a) noexcept {
  irralloc_free_aligned(p, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void operator delete[](void *p, std::align_val_t a) noexcept {
  irralloc_free_aligned(p, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void operator delete(void *p, size_t n,
                                     std::align_val_t a) noexcept {
  irralloc_free_aligned_sized(p, static_cast<size_t>(a), n);
}
IRRALLOC_PUBLIC void operator delete[](void *p, size_t n,
                                       std::align_val_t a) noexcept {
  irralloc_free_aligned_sized(p, static_cast<size_t>(a), n);
}
IRRALLOC_PUBLIC void operator delete(void *p, std::align_val_t a,
                                     const std::nothrow_t &) noexcept {
  irralloc_free_aligned(p, static_cast<size_t>(a));
}
IRRALLOC_PUBLIC void operator delete[](void *p, std::align_val_t a,
                                       const std::nothrow_t &) noexcept {
  irralloc_free_aligned(p, static_cast<size_t>(a));
}
#endif
extern "C" {
void *IRRALLOC_SIZED_BY(n)
    __typed_alloc_v1__Znwm(const typed_alloc_descriptor_v1 *d, size_t n) {
  return allocate(d, n, 16, true);
}
void *IRRALLOC_SIZED_BY(n)
    __typed_alloc_v1__Znam(const typed_alloc_descriptor_v1 *d, size_t n) {
  return allocate(d, n, 16, true);
}
void *IRRALLOC_SIZED_BY_OR_NULL(n)
    __typed_alloc_v1__ZnwmRKSt9nothrow_t(const typed_alloc_descriptor_v1 *d,
                                         size_t n, const std::nothrow_t &) {
  return allocate_nothrow(d, n, 16, true);
}
void *IRRALLOC_SIZED_BY_OR_NULL(n)
    __typed_alloc_v1__ZnamRKSt9nothrow_t(const typed_alloc_descriptor_v1 *d,
                                         size_t n, const std::nothrow_t &) {
  return allocate_nothrow(d, n, 16, true);
}
void *IRRALLOC_SIZED_BY(n)
    __typed_alloc_v1__ZnwmSt11align_val_t(const typed_alloc_descriptor_v1 *d,
                                          size_t n, std::align_val_t a) {
  return allocate(d, n, static_cast<size_t>(a), true);
}
void *IRRALLOC_SIZED_BY(n)
    __typed_alloc_v1__ZnamSt11align_val_t(const typed_alloc_descriptor_v1 *d,
                                          size_t n, std::align_val_t a) {
  return allocate(d, n, static_cast<size_t>(a), true);
}
void *IRRALLOC_SIZED_BY_OR_NULL(n)
    __typed_alloc_v1__ZnwmSt11align_val_tRKSt9nothrow_t(
        const typed_alloc_descriptor_v1 *d, size_t n, std::align_val_t a,
        const std::nothrow_t &) {
  return allocate_nothrow(d, n, static_cast<size_t>(a), true);
}
void *IRRALLOC_SIZED_BY_OR_NULL(n)
    __typed_alloc_v1__ZnamSt11align_val_tRKSt9nothrow_t(
        const typed_alloc_descriptor_v1 *d, size_t n, std::align_val_t a,
        const std::nothrow_t &) {
  return allocate_nothrow(d, n, static_cast<size_t>(a), true);
}
void __typed_alloc_v1__ZdlPv(const typed_alloc_descriptor_v1 *d,
                             void *p) noexcept {
  __typed_alloc_v1_free(d, p);
}
void __typed_alloc_v1__ZdaPv(const typed_alloc_descriptor_v1 *d,
                             void *p) noexcept {
  __typed_alloc_v1_free(d, p);
}
void __typed_alloc_v1__ZdlPvm(const typed_alloc_descriptor_v1 *d, void *p,
                              size_t n) noexcept {
  __typed_alloc_v1_free_sized(d, p, n);
}
void __typed_alloc_v1__ZdaPvm(const typed_alloc_descriptor_v1 *d, void *p,
                              size_t n) noexcept {
  __typed_alloc_v1_free_sized(d, p, n);
}
void __typed_alloc_v1__ZdlPvRKSt9nothrow_t(const typed_alloc_descriptor_v1 *d,
                                           void *p,
                                           const std::nothrow_t &) noexcept {
  __typed_alloc_v1_free(d, p);
}
void __typed_alloc_v1__ZdaPvRKSt9nothrow_t(const typed_alloc_descriptor_v1 *d,
                                           void *p,
                                           const std::nothrow_t &) noexcept {
  __typed_alloc_v1_free(d, p);
}
void __typed_alloc_v1__ZdlPvSt11align_val_t(const typed_alloc_descriptor_v1 *d,
                                            void *p,
                                            std::align_val_t a) noexcept {
  irralloc_typed_free_aligned(d, p, static_cast<size_t>(a));
}
void __typed_alloc_v1__ZdaPvSt11align_val_t(const typed_alloc_descriptor_v1 *d,
                                            void *p,
                                            std::align_val_t a) noexcept {
  irralloc_typed_free_aligned(d, p, static_cast<size_t>(a));
}
void __typed_alloc_v1__ZdlPvmSt11align_val_t(const typed_alloc_descriptor_v1 *d,
                                             void *p, size_t n,
                                             std::align_val_t a) noexcept {
  __typed_alloc_v1_free_aligned_sized(d, p, static_cast<size_t>(a), n);
}
void __typed_alloc_v1__ZdaPvmSt11align_val_t(const typed_alloc_descriptor_v1 *d,
                                             void *p, size_t n,
                                             std::align_val_t a) noexcept {
  __typed_alloc_v1_free_aligned_sized(d, p, static_cast<size_t>(a), n);
}
void __typed_alloc_v1__ZdlPvSt11align_val_tRKSt9nothrow_t(
    const typed_alloc_descriptor_v1 *d, void *p, std::align_val_t a,
    const std::nothrow_t &) noexcept {
  irralloc_typed_free_aligned(d, p, static_cast<size_t>(a));
}
void __typed_alloc_v1__ZdaPvSt11align_val_tRKSt9nothrow_t(
    const typed_alloc_descriptor_v1 *d, void *p, std::align_val_t a,
    const std::nothrow_t &) noexcept {
  irralloc_typed_free_aligned(d, p, static_cast<size_t>(a));
}
}
