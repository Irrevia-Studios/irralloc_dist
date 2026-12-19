#define _GNU_SOURCE
#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

struct output {
  size_t bytes, calls;
  int fail, cancel;
};
static _Atomic int completed;
static _Atomic int callback_completed, stream_closed;

enum { REPORT_THREADS = 4, REPORTS_PER_THREAD = 32 };
struct report_stream {
  FILE *stream;
  pthread_barrier_t start;
};

static void *write_reports(void *argument) {
  struct report_stream *shared = argument;
  int ready = pthread_barrier_wait(&shared->start);
  assert(ready == 0 || ready == PTHREAD_BARRIER_SERIAL_THREAD);
  for (unsigned i = 0; i < REPORTS_PER_THREAD; ++i) {
    int (*info)(int, FILE *) = i % 2 == 0 ? malloc_info : irralloc_malloc_info;
    assert(info(0, shared->stream) == 0);
  }
  return NULL;
}

static void shared_stream(void) {
  char *text = NULL;
  size_t bytes = 0;
  struct report_stream shared = {.stream = open_memstream(&text, &bytes)};
  assert(shared.stream);
  assert(pthread_barrier_init(&shared.start, NULL, REPORT_THREADS) == 0);
  pthread_t threads[REPORT_THREADS];
  for (unsigned i = 0; i < REPORT_THREADS; ++i)
    assert(pthread_create(&threads[i], NULL, write_reports, &shared) == 0);
  for (unsigned i = 0; i < REPORT_THREADS; ++i)
    assert(pthread_join(threads[i], NULL) == 0);
  assert(pthread_barrier_destroy(&shared.start) == 0);
  assert(fclose(shared.stream) == 0);

  const char open[] = "<malloc version=\"irralloc-1\">\n";
  const char close[] = "</malloc>\n";
  const char *at = text;
  for (unsigned i = 0; i < REPORT_THREADS * REPORTS_PER_THREAD; ++i) {
    assert(strncmp(at, open, sizeof(open) - 1) == 0);
    const char *body = at + sizeof(open) - 1;
    const char *end = strstr(body, close);
    const char *next = strstr(body, open);
    assert(end && (!next || next > end));
    at = end + sizeof(close) - 1;
  }
  assert(at == text + bytes);
  free(text);
}

static ssize_t output_write(void *argument, const char *text, size_t count) {
  struct output *output = argument;
  assert(text && count);
  int previous;
  assert(pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &previous) == 0);
  assert(previous == PTHREAD_CANCEL_DISABLE);
  void *allocation = irralloc_malloc(37);
  assert(allocation);
  memset(allocation, 0x57, 37);
  irralloc_free(allocation);
  ++output->calls;
  if (output->cancel && output->calls == 1)
    assert(pthread_cancel(pthread_self()) == 0);
  if (output->fail) {
    errno = EIO;
    return 0;
  }
  output->bytes += count;
  atomic_store(&callback_completed, 1);
  return (ssize_t)count;
}

static FILE *output_stream(struct output *output) {
  cookie_io_functions_t functions = {.write = output_write};
  FILE *stream = fopencookie(output, "w", functions);
  assert(stream);
  assert(setvbuf(stream, NULL, _IONBF, 0) == 0);
  return stream;
}

static void close_stream(void *argument) {
  assert(fclose(argument) == 0);
  atomic_store(&stream_closed, 1);
}

static void *async_control(void *argument) {
  (void)argument;
  /* Compare with the installed libc's result for the same native transition.
   * Some versions report NULL here instead of PTHREAD_CANCELED. */
  assert(pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, NULL) == 0);
  assert(pthread_setcanceltype(PTHREAD_CANCEL_ASYNCHRONOUS, NULL) == 0);
  assert(pthread_cancel(pthread_self()) == 0);
  assert(pthread_setcancelstate(PTHREAD_CANCEL_ENABLE, NULL) == 0);
  abort();
}

static void *pending(void *argument) {
  const char *mode = argument;
  assert(pthread_setcanceltype(PTHREAD_CANCEL_DEFERRED, NULL) == 0);
  if (strcmp(mode, "entropy") == 0) {
    assert(pthread_cancel(pthread_self()) == 0);
    /* Repeated independent choices exhaust several RNG reseed intervals. */
    for (size_t i = 0; i < 120000; ++i) {
      void *allocation = irralloc_malloc(37);
      assert(allocation);
      irralloc_free(allocation);
    }
  } else if (strcmp(mode, "diagnostic") == 0) {
    void *allocation = irralloc_malloc(37);
    assert(allocation);
    assert(pthread_cancel(pthread_self()) == 0);
    irralloc_refcount_dec(allocation);
    irralloc_free(allocation);
  } else {
    struct output output = {0};
    FILE *stream = output_stream(&output);
    int asynchronous = strncmp(mode, "async", 5) == 0;
    int (*info)(int, FILE *) =
        strstr(mode, "alias") ? malloc_info : irralloc_malloc_info;
    pthread_cleanup_push(close_stream, stream);
    if (asynchronous) {
      /* Queue asynchronous cancellation inside the protected FILE callback. */
      output.cancel = 1;
      assert(pthread_setcanceltype(PTHREAD_CANCEL_ASYNCHRONOUS, NULL) == 0);
      (void)info(0, stream);
      abort();
    }
    assert(strncmp(mode, "deferred", 8) == 0);
    assert(pthread_cancel(pthread_self()) == 0);
    assert(info(0, stream) == 0);
    assert(output.bytes && output.calls);
    atomic_store(&completed, 1);
    pthread_testcancel();
    pthread_cleanup_pop(1);
    abort();
  }
  atomic_store(&completed, 1);
  pthread_testcancel();
  abort();
}

int main(int argc, char **argv) {
  assert(argc == 2);
  if (strcmp(argv[1], "shared-stream") == 0) {
    shared_stream();
  } else if (strcmp(argv[1], "streams") == 0) {
    struct output output = {0};
    FILE *stream = output_stream(&output);
    assert(irralloc_malloc_info(0, stream) == 0);
    assert(output.calls && output.bytes && !ferror(stream));
    int previous;
    assert(pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &previous) == 0);
    assert(previous == PTHREAD_CANCEL_ENABLE);
    assert(irralloc_malloc_info(0, stream) == 0);
    assert(pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &previous) == 0);
    assert(previous == PTHREAD_CANCEL_DISABLE);
    assert(pthread_setcancelstate(PTHREAD_CANCEL_ENABLE, NULL) == 0);
    assert(fclose(stream) == 0);
    output = (struct output){.fail = 1};
    stream = output_stream(&output);
    errno = 0;
    assert(irralloc_malloc_info(0, stream) == -1);
    assert(errno == EIO && ferror(stream));
    assert(fclose(stream) == 0);
  } else {
    pthread_t thread;
    void *expected = PTHREAD_CANCELED;
    int asynchronous = strncmp(argv[1], "async", 5) == 0;
    if (asynchronous) {
      assert(pthread_create(&thread, NULL, async_control, NULL) == 0);
      assert(pthread_join(thread, &expected) == 0);
    }
    assert(pthread_create(&thread, NULL, pending, argv[1]) == 0);
    void *result;
    assert(pthread_join(thread, &result) == 0);
    assert(result == expected);
    assert(atomic_load(&completed) == !asynchronous);
    if (asynchronous || strncmp(argv[1], "deferred", 8) == 0)
      assert(atomic_load(&callback_completed) && atomic_load(&stream_closed));
    /* A cancellation must not strand an allocator gate. */
    void *allocation = irralloc_malloc(37);
    assert(allocation);
    irralloc_free(allocation);
  }
}
