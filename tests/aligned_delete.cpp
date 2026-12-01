#include "fixture_number.h"
#include "irralloc.h"
#include <cassert>
#include <cstdlib>
#include <cstring>
int main(int argc, char **argv) {
  assert(argc == 3);
  const size_t n = static_cast<size_t>(fixture_number(argv[2], 10, SIZE_MAX));
  void *p = ::operator new(n, std::align_val_t(65536));
  assert(p);
  if (std::strcmp(argv[1], "unsized") == 0)
    ::operator delete(p, std::align_val_t(4096));
  else if (std::strcmp(argv[1], "array") == 0)
    ::operator delete[](p, std::align_val_t(4096));
  else if (std::strcmp(argv[1], "sized") == 0)
    ::operator delete(p, n, std::align_val_t(4096));
  else if (std::strcmp(argv[1], "nothrow") == 0)
    ::operator delete(p, std::align_val_t(4096), std::nothrow);
  else if (std::strcmp(argv[1], "nothrow-array") == 0)
    ::operator delete[](p, std::align_val_t(4096), std::nothrow);
  else if (std::strcmp(argv[1], "valid") == 0) {
    ::operator delete(p, std::align_val_t(65536));
    return 0;
  } else if (std::strcmp(argv[1], "zero") == 0)
    ::operator delete(p, std::align_val_t(0));
  else
    std::abort();
  return 99;
}
