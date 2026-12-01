#include "irralloc.h"
#include <cassert>
#include <cstdlib>
#include <cstring>
int main() {
  typed_alloc_descriptor_v1 d = {
      1, 1, {0}, sizeof(int), alignof(int), "isolated-cpp"};
  d.identity[0] = 0xe3;
  assert(__typed_alloc_v1_isolate_type(&d) == 0);
  void *p = __typed_alloc_v1__Znwm(&d, 24);
  assert(p);
  ::operator delete(p);
  p = __typed_alloc_v1__ZnwmSt11align_val_t(&d, 24, std::align_val_t(64));
  assert(p);
  assert(reinterpret_cast<uintptr_t>(p) % 64 == 0);
  ::operator delete(p, size_t(24), std::align_val_t(64));
  assert(__typed_alloc_v1_set_strict_free_type_checking(1) == 0);
  p = __typed_alloc_v1__Znam(&d, 40);
  assert(p);
  p = std::realloc(p, 700);
  assert(p);
  typed_alloc_descriptor_v1 actual;
  assert(__typed_alloc_v1_describe(p, &actual) == 0);
  assert(std::memcmp(actual.identity, d.identity, 32) == 0);
  __typed_alloc_v1_free(&d, p);
  return 0;
}
