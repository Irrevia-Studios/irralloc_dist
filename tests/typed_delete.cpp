#include "fixture_number.h"
#include "irralloc.h"
#include <cassert>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <initializer_list>

static_assert(noexcept(__typed_alloc_v1__ZdlPv(nullptr, nullptr)));
static_assert(noexcept(__typed_alloc_v1__ZdaPvmSt11align_val_t(
    nullptr, nullptr, 0, std::align_val_t(0))));

static void release(unsigned form, const typed_alloc_descriptor_v1 *d, void *p,
                    size_t n, size_t a) noexcept {
  auto alignment = std::align_val_t(a);
  switch (form) {
  case 0:
    __typed_alloc_v1__ZdlPv(d, p);
    break;
  case 1:
    __typed_alloc_v1__ZdaPv(d, p);
    break;
  case 2:
    __typed_alloc_v1__ZdlPvm(d, p, n);
    break;
  case 3:
    __typed_alloc_v1__ZdaPvm(d, p, n);
    break;
  case 4:
    __typed_alloc_v1__ZdlPvRKSt9nothrow_t(d, p, std::nothrow);
    break;
  case 5:
    __typed_alloc_v1__ZdaPvRKSt9nothrow_t(d, p, std::nothrow);
    break;
  case 6:
    __typed_alloc_v1__ZdlPvSt11align_val_t(d, p, alignment);
    break;
  case 7:
    __typed_alloc_v1__ZdaPvSt11align_val_t(d, p, alignment);
    break;
  case 8:
    __typed_alloc_v1__ZdlPvmSt11align_val_t(d, p, n, alignment);
    break;
  case 9:
    __typed_alloc_v1__ZdaPvmSt11align_val_t(d, p, n, alignment);
    break;
  case 10:
    __typed_alloc_v1__ZdlPvSt11align_val_tRKSt9nothrow_t(d, p, alignment,
                                                         std::nothrow);
    break;
  default:
    assert(form == 11);
    __typed_alloc_v1__ZdaPvSt11align_val_tRKSt9nothrow_t(d, p, alignment,
                                                         std::nothrow);
    break;
  }
}

static void *allocate(unsigned form, const typed_alloc_descriptor_v1 *d,
                      size_t n, size_t a) {
  if (form < 6)
    return form % 2 ? __typed_alloc_v1__Znam(d, n)
                    : __typed_alloc_v1__Znwm(d, n);
  return form % 2
             ? __typed_alloc_v1__ZnamSt11align_val_t(d, n, std::align_val_t(a))
             : __typed_alloc_v1__ZnwmSt11align_val_t(d, n, std::align_val_t(a));
}

struct Object {
  static unsigned destroyed;
  ~Object() { ++destroyed; }
};
unsigned Object::destroyed;
struct Fails {
  Fails() { throw 17; }
};

int main(int argc, char **argv) {
  const char *mode = argc > 1 ? argv[1] : "positive";
  unsigned mask = argc > 2 ? static_cast<unsigned>(fixture_number(
                                 argv[2], 10, TYPED_ALLOC_CHECK_ALL))
                           : 0;
  typed_alloc_descriptor_v1 d = {
      1, 1, {0xd7}, sizeof(Object), alignof(Object), "typed-delete-fixture"};
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  if (!std::strcmp(mode, "positive")) {
    const size_t sizes[] = {0, 37, 500, 300001};
    for (unsigned form = 0; form < 12; ++form) {
      const auto *invalid =
          reinterpret_cast<const typed_alloc_descriptor_v1 *>(uintptr_t(1));
      release(form, invalid, nullptr, SIZE_MAX, 0);
      for (unsigned known = 0; known < 2; ++known) {
        const auto *descriptor = known ? &d : nullptr;
        for (size_t n : sizes) {
          for (size_t a : {size_t(64), size_t(65536)}) {
            errno = EDOM;
            void *p = allocate(form, descriptor, n, a);
            assert(p && errno == EDOM);
            if (n)
              std::memset(p, 0x39, n);
            __typed_alloc_v1_refcount_inc(descriptor, p);
            release(form, descriptor, p, n, a);
            assert(errno == EDOM && irralloc_malloc_usable_size(p) >= n);
            typed_alloc_descriptor_v1 actual;
            assert(__typed_alloc_v1_describe(p, &actual) == 0);
            assert(actual.flags == (known ? TYPED_ALLOC_KNOWN : 0));
            for (size_t i = 0; i < n; ++i)
              assert(static_cast<unsigned char *>(p)[i] == 0x39);
            __typed_alloc_v1_refcount_dec(descriptor, p);
          }
        }
      }
    }
    /* The caller performs destruction before the raw delete adapter. */
    void *storage = __typed_alloc_v1__Znwm(&d, sizeof(Object));
    auto *object = ::new (storage) Object;
    object->~Object();
    __typed_alloc_v1__ZdlPvm(&d, storage, sizeof(Object));
    assert(Object::destroyed == 1);
    /* Descriptor-aware cleanup is callable when construction throws. */
    typed_alloc_descriptor_v1 failure = {
        1, 1, {0xd8}, sizeof(Fails), alignof(Fails), "throwing-fixture"};
    storage = __typed_alloc_v1__ZnwmRKSt9nothrow_t(&failure, sizeof(Fails),
                                                   std::nothrow);
    assert(storage);
    try {
      ::new (storage) Fails;
      assert(false);
    } catch (int value) {
      assert(value == 17);
      __typed_alloc_v1__ZdlPvRKSt9nothrow_t(&failure, storage, std::nothrow);
    }
    return 0;
  }
  unsigned form =
      argc > 3 ? static_cast<unsigned>(fixture_number(argv[3], 10, 11)) : 0;
  size_t n =
      argc > 4 ? static_cast<size_t>(fixture_number(
                     argv[4], 10,
                     !std::strcmp(mode, "size") ? SIZE_MAX - 900000 : SIZE_MAX))
               : 500;
  void *p = allocate(form, &d, n, 64);
  auto wrong = d;
  wrong.identity[31] = 1;
  if (!std::strcmp(mode, "wrong"))
    release(form, &wrong, p, n, 64);
  else if (!std::strcmp(mode, "unknown"))
    release(form, nullptr, p, n, 64);
  else if (!std::strcmp(mode, "size"))
    release(form, &d, p, n + 900000, 64);
  else {
    assert(!std::strcmp(mode, "alignment"));
    release(form, &d, p, n, 65536);
  }
  return 0;
}
