#include "fixture_number.h"
#include "irralloc.h"
#include <cassert>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <stdexcept>
#include <string>
#include <vector>
static int calls = 0;
static void handler() {
  ++calls;
  throw std::bad_alloc();
}
static void unusual_handler() {
  ++calls;
  throw 7;
}
struct alignas(8192) Aligned {
  unsigned char data[37];
};
struct Fails {
  Fails() { throw std::runtime_error("constructor"); }
};
struct ArrayFails {
  static int alive, attempts;
  ArrayFails() {
    if (++attempts == 4)
      throw 9;
    ++alive;
  }
  ~ArrayFails() { --alive; }
};
int ArrayFails::alive = 0;
int ArrayFails::attempts = 0;
static void release_slot(int i, void *p) {
  switch (i) {
  case 0:
    ::operator delete(p);
    break;
  case 1:
    ::operator delete[](p);
    break;
  case 2:
    ::operator delete(p, std::nothrow);
    break;
  case 3:
    ::operator delete[](p, std::nothrow);
    break;
  case 4:
    ::operator delete(p, size_t(24), std::align_val_t(64));
    break;
  case 5:
    ::operator delete[](p, size_t(40), std::align_val_t(64));
    break;
  case 6:
    ::operator delete(p, std::align_val_t(8192), std::nothrow);
    break;
  case 7:
    ::operator delete[](p, std::align_val_t(8192), std::nothrow);
    break;
  default:
    std::abort();
  }
}
int main(int argc, char **argv) {
  bool strict = argc > 1;
  int rejected = -1;
  if (strict) {
    assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
    if (std::strncmp(argv[1], "strict-delete-", 14) == 0) {
      rejected = static_cast<int>(fixture_number(argv[1] + 14, 10, 7));
    } else {
      assert(std::strcmp(argv[1], "strict") == 0);
    }
  }
  auto *p = new int(73);
  assert(*p == 73);
  delete p;
  auto *array = new std::string[11];
  array[5] = "allocator";
  assert(array[5] == "allocator");
  delete[] array;
  auto *aligned = new Aligned;
  assert(reinterpret_cast<uintptr_t>(aligned) % 8192 == 0);
  delete aligned;
  aligned = new (std::nothrow) Aligned;
  assert(aligned);
  delete aligned;
  try {
    (void)new Fails;
    assert(false);
  } catch (const std::runtime_error &) {
  }
  try {
    (void)new ArrayFails[8];
    assert(false);
  } catch (int value) {
    assert(value == 9 && ArrayFails::alive == 0);
  }
  auto before = std::set_new_handler(handler);
  try {
    (void)::operator new(std::numeric_limits<size_t>::max());
    assert(false);
  } catch (const std::bad_alloc &) {
  }
  assert(calls == 1);
  assert(::operator new[](std::numeric_limits<size_t>::max(), std::nothrow) ==
         nullptr);
  assert(calls == 2);
  std::set_new_handler(unusual_handler);
  assert(::operator new(std::numeric_limits<size_t>::max(), std::nothrow) ==
         nullptr);
  assert(calls == 3);
  std::set_new_handler(before);
  typed_alloc_descriptor_v1 d = {1, 1, {0}, sizeof(int), alignof(int), "int"};
  d.identity[31] = 0xa5;
  auto *raw = __typed_alloc_v1__ZnamSt11align_val_tRKSt9nothrow_t(
      &d, 40, std::align_val_t(64), std::nothrow);
  assert(raw && __builtin_object_size(raw, 0) == 40);
  __typed_alloc_v1_free(&d, raw);
  void *slots[8] = {
      __typed_alloc_v1__Znwm(&d, 24),
      __typed_alloc_v1__Znam(&d, 40),
      __typed_alloc_v1__ZnwmRKSt9nothrow_t(&d, 24, std::nothrow),
      __typed_alloc_v1__ZnamRKSt9nothrow_t(&d, 40, std::nothrow),
      __typed_alloc_v1__ZnwmSt11align_val_t(&d, 24, std::align_val_t(64)),
      __typed_alloc_v1__ZnamSt11align_val_t(&d, 40, std::align_val_t(64)),
      __typed_alloc_v1__ZnwmSt11align_val_tRKSt9nothrow_t(
          &d, 24, std::align_val_t(8192), std::nothrow),
      __typed_alloc_v1__ZnamSt11align_val_tRKSt9nothrow_t(
          &d, 40, std::align_val_t(8192), std::nothrow)};
  for (int i = 0; i < 8; i++) {
    assert(slots[i]);
    typed_alloc_descriptor_v1 actual;
    assert(__typed_alloc_v1_describe(slots[i], &actual) == 0);
    assert(std::memcmp(actual.identity, d.identity, 32) == 0);
  }
  for (int i = 0; i < 8; i++) {
    if (!strict || i == rejected)
      release_slot(i, slots[i]);
    else
      __typed_alloc_v1_free(&d, slots[i]);
  }
  assert(rejected == -1);
  std::vector<std::string> words;
  for (int i = 0; i < 4000; i++)
    words.emplace_back(size_t(i % 199), 'x');
  for (int i = 0; i < 4000; i++)
    assert(words[i].size() == size_t(i % 199));
}
