#include "irralloc.h"
#include <cassert>
#include <cstdio>
#include <cstring>
#include <limits>
#include <vector>

#if defined(__GLIBCXX__)
#ifndef _GLIBCXX_ASSERTIONS
#error "libstdc++ assertions must be enabled"
#endif
#ifdef _GLIBCXX_DEBUG
#error "ABI-changing libstdc++ debug containers are unsupported"
#endif
#elif defined(_LIBCPP_VERSION)
#if TEST_DEBUG
#if _LIBCPP_HARDENING_MODE != _LIBCPP_HARDENING_MODE_DEBUG
#error "libc++ debug builds must enable all assertions"
#endif
#else
#if _LIBCPP_HARDENING_MODE != _LIBCPP_HARDENING_MODE_FAST
#error "libc++ production builds must use FAST hardening"
#endif
#endif
#else
#error "unrecognized C++ standard library"
#endif

static void application_handler() { throw 17; }
static unsigned handler_calls;
static void returning_handler() noexcept {
  ++handler_calls;
  std::set_new_handler(nullptr);
}

int main(int argc, char **) {
  if (argc > 2) {
    using WrongHandler = void (*)(int);
    std::new_handler handler = application_handler;
    WrongHandler wrong;
    static_assert(sizeof(wrong) == sizeof(handler));
    /* Negative control: the function sanitizer must still reject this
     * intentionally incompatible call in application code. */
    std::memcpy(&wrong, &handler, sizeof(wrong));
    wrong(1);
    return 1;
  }
  if (argc > 1) {
    std::vector<int> values(1, 7);
    volatile int outside = values[1];
    (void)outside;
    return 1;
  }
  auto previous = std::set_new_handler(nullptr);
  const size_t impossible = std::numeric_limits<size_t>::max();
  try {
    (void)__typed_alloc_v1__Znwm(nullptr, impossible);
    assert(false);
  } catch (const std::bad_alloc &error) {
    assert(std::strcmp(error.what(), "[irralloc] C++ allocation failed") == 0);
  }
  assert(__typed_alloc_v1__ZnwmRKSt9nothrow_t(nullptr, impossible,
                                              std::nothrow) == nullptr);
  std::set_new_handler(application_handler);
  try {
    (void)__typed_alloc_v1__Znwm(nullptr, impossible);
    assert(false);
  } catch (int value) {
    assert(value == 17);
  }
  assert(__typed_alloc_v1__ZnamRKSt9nothrow_t(nullptr, impossible,
                                              std::nothrow) == nullptr);
  std::set_new_handler(returning_handler);
  try {
    (void)__typed_alloc_v1__Znwm(nullptr, impossible);
    assert(false);
  } catch (const std::bad_alloc &) {
    assert(handler_calls == 1);
  }
  std::set_new_handler(previous);
#if defined(_LIBCPP_VERSION)
  std::puts("libc++");
#else
  std::puts("libstdc++");
#endif
}
