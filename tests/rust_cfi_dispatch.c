#include <assert.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef size_t (*Callback)(size_t);
extern size_t irralloc_cfi_fixture_invoke(Callback, size_t);
extern size_t irralloc_cfi_fixture_good(size_t);
extern size_t irralloc_cfi_fixture_other(size_t);
extern double irralloc_cfi_fixture_wrong(double);

int main(void) {
  const char *const mode = getenv("IRRALLOC_CFI_MODE");
  if (mode == NULL)
    return 2;
  // Each target runs correctly through its declared ABI before dispatch.
  assert(irralloc_cfi_fixture_good(35) == 42);
  assert(irralloc_cfi_fixture_other(35) == 44);
  assert(irralloc_cfi_fixture_wrong(35.0) == 42.0);
  (void)puts("targets-ok");
  (void)fflush(stdout);
  if (strcmp(mode, "good") == 0) {
    assert(irralloc_cfi_fixture_invoke(irralloc_cfi_fixture_good, 35) == 42);
    (void)puts("returned-42");
  } else if (strcmp(mode, "other") == 0) {
    assert(irralloc_cfi_fixture_invoke(irralloc_cfi_fixture_other, 35) == 44);
    (void)puts("returned-44");
  } else {
    double (*wrong)(double) = irralloc_cfi_fixture_wrong;
    Callback callback;
    static_assert(sizeof(callback) == sizeof(wrong),
                  "Fixture requires matching function-pointer representations");
    assert(strcmp(mode, "wrong") == 0);
    // Intentional incompatible input: the Rust caller must trap before calling
    // this otherwise executable function through the wrong signature.
    memcpy(&callback, &wrong, sizeof(callback));
    (void)irralloc_cfi_fixture_invoke(callback, 35);
    return 99;
  }
  return 0;
}
