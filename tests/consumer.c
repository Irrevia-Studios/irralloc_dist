/* Uninstrumented standard-API consumer; interposition is supplied externally.
 */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
  unsigned char *p = calloc(301, 1);
  assert(p);
  for (int i = 0; i < 301; i++)
    assert(p[i] == 0);
  memset(p, 91, 301);
  p = realloc(p, 600);
  assert(p);
  for (int i = 0; i < 301; i++)
    assert(p[i] == 91);
  free(p);
  puts("standard consumer passed");
}
