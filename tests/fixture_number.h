#ifndef IRRALLOC_TEST_FIXTURE_NUMBER_H
#define IRRALLOC_TEST_FIXTURE_NUMBER_H

#include <errno.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

static inline uintmax_t fixture_number(const char *text, int base,
                                       uintmax_t maximum) {
  char *end;
  errno = 0;
  uintmax_t value = strtoumax(text, &end, base);
  if (text[0] < '0' || (text[0] > '9' && base != 16) || end == text ||
      *end != '\0' || errno != 0 || value > maximum) {
    fputs("invalid numeric fixture argument\n", stderr);
    exit(2);
  }
  return value;
}

#endif
