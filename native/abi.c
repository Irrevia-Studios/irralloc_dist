/* ABI aliases and the initial-exec TLS primitive; all allocator policy is Rust.
 */
#include "irralloc.h"
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <stdlib.h>

/* Private TLS bridges plus ABI aliases absent from older libc headers. */
unsigned irralloc_thread_arena_get(void);
void irralloc_thread_arena_set(unsigned);
void *irralloc_bootstrap_state_get(void);
void irralloc_bootstrap_state_set(void *);
unsigned irralloc_failure_reason_get(void);
void irralloc_failure_reason_set(unsigned);
int irralloc_malloc_info_impl(FILE *);
static _Thread_local unsigned allocation_failure_reason
    __attribute__((tls_model("initial-exec")));
unsigned irralloc_failure_reason_get(void) { return allocation_failure_reason; }
void irralloc_failure_reason_set(unsigned reason) {
  allocation_failure_reason = reason;
}
IRRALLOC_PUBLIC void free_sized(void *, size_t);
IRRALLOC_PUBLIC void free_aligned_sized(void *, size_t, size_t);
IRRALLOC_PUBLIC int posix_memalign(void **, size_t, size_t);
IRRALLOC_PUBLIC size_t malloc_object_size(const void *);
IRRALLOC_PUBLIC size_t malloc_object_size_fast(const void *);
static _Thread_local unsigned thread_arena
    __attribute__((tls_model("initial-exec"))) = UINT_MAX;
unsigned irralloc_thread_arena_get(void) { return thread_arena; }
void irralloc_thread_arena_set(unsigned arena) { thread_arena = arena; }
/* Registration may allocate recursively. Only its initializing thread may
 * observe the completed state before atfork registration finishes. */
static _Thread_local void *bootstrap_state
    __attribute__((tls_model("initial-exec")));
void *irralloc_bootstrap_state_get(void) { return bootstrap_state; }
void irralloc_bootstrap_state_set(void *state) { bootstrap_state = state; }
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(n) malloc(size_t n) {
  return irralloc_malloc(n);
}
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_ARRAY_BYTES(a, b))
    calloc(size_t a, size_t b) {
  return irralloc_calloc(a, b);
}
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(n) realloc(void *p, size_t n) {
  return irralloc_realloc(p, n);
}
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_ARRAY_BYTES(a, b))
    reallocarray(void *p, size_t a, size_t b) {
  return irralloc_reallocarray(p, a, b);
}
IRRALLOC_PUBLIC void free(void *p) { irralloc_free(p); }
IRRALLOC_PUBLIC void free_sized(void *p, size_t n) {
  irralloc_free_sized(p, n);
}
IRRALLOC_PUBLIC void free_aligned_sized(void *p, size_t a, size_t n) {
  irralloc_free_aligned_sized(p, a, n);
}
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(n)
    aligned_alloc(size_t a, size_t n) {
  return irralloc_aligned_alloc(a, n);
}
/* The libc declarations carry raw ABI pointers. These adapters forward them
 * for allocator-side validation without accessing caller buffer storage. */
#ifdef __clang__
#pragma clang unsafe_buffer_usage begin
#endif
IRRALLOC_PUBLIC int posix_memalign(void **p, size_t a, size_t n) {
  return irralloc_posix_memalign(p, a, n);
}
#ifdef __clang__
#pragma clang unsafe_buffer_usage end
#endif
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(n)
    memalign(size_t a, size_t n) {
  return irralloc_aligned_alloc(a, n);
}
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(n) valloc(size_t n) {
  return irralloc_valloc(n);
}
IRRALLOC_PUBLIC void *IRRALLOC_SIZED_BY_OR_NULL(IRRALLOC_PAGE_ROUNDED_BYTES(n))
    pvalloc(size_t n) {
  return irralloc_pvalloc(n);
}
IRRALLOC_PUBLIC size_t malloc_usable_size(void *p) {
  return irralloc_malloc_usable_size(p);
}
IRRALLOC_PUBLIC size_t malloc_object_size(const void *p) {
  return irralloc_malloc_object_size(p);
}
IRRALLOC_PUBLIC size_t malloc_object_size_fast(const void *p) {
  return irralloc_malloc_object_size_fast(p);
}
IRRALLOC_PUBLIC int malloc_trim(size_t n) { return irralloc_malloc_trim(n); }
IRRALLOC_PUBLIC int mallopt(int a, int b) { return irralloc_mallopt(a, b); }
IRRALLOC_PUBLIC void malloc_stats(void) { irralloc_malloc_stats(); }
IRRALLOC_PUBLIC struct mallinfo mallinfo(void) { return irralloc_mallinfo(); }
IRRALLOC_PUBLIC struct mallinfo2 mallinfo2(void) {
  return irralloc_mallinfo2();
}
/* Keep one complete XML record together on a shared stream. Disable
 * cancellation across the FILE lock and Rust formatting, then release the
 * lock before restoring the caller's state, which can deliver cancellation.
 * FILE pointers are opaque libc handles and are only forwarded here.
 */
#ifdef __clang__
#pragma clang unsafe_buffer_usage begin
#endif
IRRALLOC_PUBLIC int irralloc_malloc_info(int options, FILE *stream) {
  int previous, result, saved_errno;
  if (options != 0 || stream == NULL) {
    errno = EINVAL;
    return -1;
  }
  if (pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &previous) != 0)
    abort();
  flockfile(stream);
  result = irralloc_malloc_info_impl(stream);
  saved_errno = errno;
  funlockfile(stream);
  if (pthread_setcancelstate(previous, NULL) != 0)
    abort();
  errno = saved_errno;
  return result;
}
IRRALLOC_PUBLIC int malloc_info(int a, FILE *p) {
  if (a != 0)
    return EINVAL;
  return irralloc_malloc_info(a, p);
}
#ifdef __clang__
#pragma clang unsafe_buffer_usage end
#endif
