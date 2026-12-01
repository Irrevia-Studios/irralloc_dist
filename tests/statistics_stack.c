#define _GNU_SOURCE
#include <assert.h>
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>

static void *statistics(void *argument) {
  (void)argument;
  int fd = memfd_create("irralloc-statistics-stack", MFD_CLOEXEC);
  assert(fd >= 0);
  FILE *stream = fdopen(fd, "w+");
  assert(stream);
  assert(malloc_info(0, stream) == 0);
  assert(fflush(stream) == 0);
  rewind(stream);
  char line[512];
  int opened = 0, closed = 0;
  while (fgets(line, sizeof(line), stream)) {
    opened += strstr(line, "<malloc version=\"irralloc-1\">") != NULL;
    closed += strstr(line, "</malloc>") != NULL;
  }
  assert(!ferror(stream) && opened == 1 && closed == 1);
  assert(fclose(stream) == 0);
  return NULL;
}

int main(void) {
  pthread_attr_t attributes;
  assert(pthread_attr_init(&attributes) == 0);
  assert(pthread_attr_setstacksize(&attributes, 65536) == 0);
  pthread_t thread;
  assert(pthread_create(&thread, &attributes, statistics, NULL) == 0);
  assert(pthread_attr_destroy(&attributes) == 0);
  assert(pthread_join(thread, NULL) == 0);
}
