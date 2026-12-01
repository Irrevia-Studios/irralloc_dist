#include "fixture_number.h"
#include "irralloc.h"
#include <cassert>
#include <cstdlib>
#include <cstring>
int main(int argc, char **argv) {
  assert(argc >= 2);
  unsigned mask =
      static_cast<unsigned>(fixture_number(argv[1], 10, TYPED_ALLOC_CHECK_ALL));
  assert(__typed_alloc_v1_set_type_checking(mask) == 0);
  typed_alloc_descriptor_v1 d = {
      1, 1, {0x9c}, sizeof(int), alignof(int), "over-aligned-int"};
  auto *p = static_cast<unsigned char *>(
      __typed_alloc_v1__ZnwmSt11align_val_t(&d, 4097, std::align_val_t(8192)));
  assert(p && reinterpret_cast<uintptr_t>(p) % 8192 == 0);
  std::memset(p, 0x6d, 4097);
  if (argc > 2) {
    if (std::strcmp(argv[2], "wrong") == 0) {
      typed_alloc_descriptor_v1 wrong = d;
      wrong.identity[31] = 1;
      (void)__typed_alloc_v1_realloc(&wrong, p, 4097);
    } else
      (void)std::realloc(p, 4097);
    return 99;
  }
  const size_t sizes[] = {4097, 300001, 600001, 501};
  for (size_t n : sizes) {
    p = static_cast<unsigned char *>(__typed_alloc_v1_realloc(&d, p, n));
    assert(p);
    for (size_t i = 0; i < (n < 4097 ? n : 4097); ++i)
      assert(p[i] == 0x6d);
    typed_alloc_descriptor_v1 actual;
    assert(__typed_alloc_v1_describe(p, &actual) == 0);
    assert(std::memcmp(actual.identity, d.identity, 32) == 0);
  }
  if (!(mask & TYPED_ALLOC_CHECK_REALLOC)) {
    p = static_cast<unsigned char *>(std::realloc(p, 700));
    assert(p);
    typed_alloc_descriptor_v1 actual;
    assert(__typed_alloc_v1_describe(p, &actual) == 0 &&
           std::memcmp(actual.identity, d.identity, 32) == 0);
  }
  __typed_alloc_v1_free(&d, p);
  return 0;
}
