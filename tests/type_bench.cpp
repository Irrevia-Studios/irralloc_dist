/* Repeatable typed/generic small-allocation throughput, not a security proof.
 */
#include "irralloc.h"
#include <array>
#include <cassert>
#include <cstdio>
#include <cstdlib>
#include <pthread.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>

namespace {
constexpr unsigned iterations = 100000;
struct Work {
  size_t size;
  size_t typed;
};
pthread_barrier_t ready;
int usage(rusage &output) {
  /* glibc publishes RUSAGE_SELF as an intentional self-referential macro. */
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdisabled-macro-expansion"
  return getrusage(RUSAGE_SELF, &output);
#pragma clang diagnostic pop
}
size_t resident_kib() {
  /* Linux keeps an inherited peak across exec; statm measures current RSS. */
  assert(getpagesize() == 4096);
  std::FILE *file = std::fopen("/proc/self/statm", "r");
  assert(file);
  size_t resident = 0;
  for (unsigned field = 0; field < 2; ++field) {
    size_t value = 0;
    int character = std::fgetc(file);
    assert(character >= '0' && character <= '9');
    do {
      const auto digit = static_cast<size_t>(character - '0');
      assert(value <= (SIZE_MAX - digit) / 10);
      value = value * 10 + digit;
      character = std::fgetc(file);
    } while (character >= '0' && character <= '9');
    assert(character == ' ' || character == '\n');
    resident = value;
  }
  assert(std::fclose(file) == 0);
  assert(resident <= SIZE_MAX / 4);
  return resident * 4;
}
void *worker(void *argument) {
  const auto work = *static_cast<const Work *>(argument);
  typed_alloc_descriptor_v1 d{};
  d.abi_version = 1;
  d.flags = TYPED_ALLOC_KNOWN;
  d.identity[0] = 0xa4;
  d.canonical_type = "throughput-fixture";
  const int status = pthread_barrier_wait(&ready);
  assert(status == 0 || status == PTHREAD_BARRIER_SERIAL_THREAD);
  for (unsigned i = 0; i < iterations; ++i) {
    void *p = work.typed ? __typed_alloc_v1_malloc(&d, work.size)
                         : irralloc_malloc(work.size);
    assert(p);
    irralloc_free(p);
  }
  return nullptr;
}
void sparse() {
  constexpr unsigned types = 10000;
  std::array<void *, types> held{};
  const bool typed = !std::getenv("FIXTURE_BENCH_GENERIC");
  rusage before{}, after{};
  assert(usage(before) == 0);
  const size_t resident_before = resident_kib();
  for (unsigned i = 0; i < types; ++i) {
    typed_alloc_descriptor_v1 d{};
    d.abi_version = 1;
    d.flags = TYPED_ALLOC_KNOWN;
    d.identity[0] = 0xa4;
    d.identity[28] = static_cast<unsigned char>(i);
    d.identity[29] = static_cast<unsigned char>(i >> 8);
    d.identity[30] = static_cast<unsigned char>(i >> 16);
    d.identity[31] = static_cast<unsigned char>(i >> 24);
    d.canonical_type = "sparse-fixture";
    held.at(i) =
        typed ? __typed_alloc_v1_malloc(&d, 500) : irralloc_malloc(500);
    assert(held.at(i));
    *static_cast<unsigned char *>(held.at(i)) = 0x43;
  }
  assert(usage(after) == 0);
  const size_t resident_after = resident_kib();
  std::printf("{\"mode\":\"sparse\",\"typed\":%s,\"types\":%u,"
              "\"request\":500,\"peak_rss_before_kib\":%ld,"
              "\"peak_rss_after_kib\":%ld,\"resident_before_kib\":%zu,"
              "\"resident_after_kib\":%zu}\n",
              typed ? "true" : "false", types, before.ru_maxrss,
              after.ru_maxrss, resident_before, resident_after);
  for (void *p : held)
    irralloc_free(p);
}
} // namespace
int main() {
  if (std::getenv("FIXTURE_BENCH_SPARSE")) {
    sparse();
    return 0;
  }
  const unsigned count = std::getenv("FIXTURE_BENCH_THREADS") ? 4U : 1U;
  for (const bool typed : {false, true}) {
    for (const size_t size : {16UL, 128UL, 500UL}) {
      std::array<pthread_t, 4> threads{};
      Work work{size, typed};
      assert(pthread_barrier_init(&ready, nullptr, count + 1) == 0);
      for (unsigned i = 0; i < count; ++i)
        assert(pthread_create(&threads.at(i), nullptr, worker, &work) == 0);
      timespec start{}, end{};
      assert(clock_gettime(CLOCK_MONOTONIC, &start) == 0);
      const int status = pthread_barrier_wait(&ready);
      assert(status == 0 || status == PTHREAD_BARRIER_SERIAL_THREAD);
      for (unsigned i = 0; i < count; ++i)
        assert(pthread_join(threads.at(i), nullptr) == 0);
      assert(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
      assert(pthread_barrier_destroy(&ready) == 0);
      const double seconds =
          static_cast<double>(end.tv_sec - start.tv_sec) +
          static_cast<double>(end.tv_nsec - start.tv_nsec) / 1000000000.0;
      std::printf("{\"typed\":%s,\"size\":%zu,\"threads\":%u,"
                  "\"operations\":%u,\"seconds\":%.9f}\n",
                  typed ? "true" : "false", size, count, iterations * count,
                  seconds);
    }
  }
}
