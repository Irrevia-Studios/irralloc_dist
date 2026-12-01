#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdint.h>
#include <unistd.h>
static atomic_uint waits, wakes;
unsigned fixture_waits(void) { return atomic_load(&waits); }
unsigned fixture_wakes(void) { return atomic_load(&wakes); }
long fixture_syscall(long number, ...) {
  assert(number == 202);
  va_list args;
  va_start(args, number);
  const uint32_t *address = va_arg(args, const uint32_t *);
  long operation = va_arg(args, long);
  long value = va_arg(args, long);
  va_end(args);
  assert(operation == 128 || operation == 129);
  if (operation == 128)
    atomic_fetch_add(&waits, 1);
  else
    atomic_fetch_add(&wakes, 1);
  long result = syscall(number, address, operation, value, NULL, NULL, 0L);
  // Deterministically exercise preservation on both paths, including the
  // legitimate wait errors EAGAIN/EINTR and an artificial wake error.
  errno = operation == 128 ? EINTR : EAGAIN;
  return result;
}
