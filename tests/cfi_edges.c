#include <assert.h>
#include <stddef.h>
#include <string.h>
extern size_t rust_callback(size_t);
extern double rust_wrong(double);
extern size_t rust_invoke(size_t (*)(size_t), size_t);
__attribute__((noinline)) static size_t native_callback(size_t value) {
  return value + 11;
}
__attribute__((noinline)) static double native_wrong(double value) {
  return value + 11;
}
__attribute__((noinline)) static size_t
native_invoke(size_t (*callback)(size_t), size_t value) {
  __asm__ volatile("" : "+r"(callback));
  return callback(value);
}
int main(int argc, char **argv) {
  if (argc == 1 || strcmp(argv[1], "native-good") == 0 ||
      strcmp(argv[1], "rust-good") == 0) {
    if (argc == 1 || strcmp(argv[1], "native-good") == 0)
      assert(native_invoke(rust_callback, 31) == 38);
    if (argc == 1 || strcmp(argv[1], "rust-good") == 0)
      assert(rust_invoke(native_callback, 31) == 42);
    return 0;
  }
  size_t (*callback)(size_t);
  if (strcmp(argv[1], "native-bad") == 0) {
    double (*wrong)(double) = rust_wrong;
    memcpy(&callback, &wrong, sizeof(callback));
    (void)native_invoke(callback, 31);
  } else {
    assert(strcmp(argv[1], "rust-bad") == 0);
    double (*wrong)(double) = native_wrong;
    memcpy(&callback, &wrong, sizeof(callback));
    (void)rust_invoke(callback, 31);
  }
  return 99;
}
