#include "irralloc.h"
#include <assert.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

int fixture_gvisor_purges(void);
int fixture_gvisor_clocks(void);
int fixture_gvisor_pkey_protects(void);
int main(void) {
  errno = EDOM;
  unsigned char *p = irralloc_malloc(300001);
  assert(p && errno == EDOM);
  p[0] = 0x51;
  irralloc_refcount_inc(p);
  irralloc_free(p);
  assert(p[0] == 0x51);
  irralloc_refcount_dec(p);
  const char *mode = getenv("IRRALLOC_TEST_GVISOR");
  if (mode && (strcmp(mode, "all") == 0 || strcmp(mode, "purge") == 0))
    assert(fixture_gvisor_purges() > 0);
  pid_t child = fork();
  assert(child >= 0);
  if (!child) {
    assert(__typed_alloc_v1_set_type_checking(7) == -1 && errno == EPERM);
    _exit(0);
  }
  int status;
  assert(waitpid(child, &status, 0) == child);
  assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
  assert(__typed_alloc_v1_set_type_checking(7) == 0);
  /* pkey_alloc is unavailable in this shim. Metadata must commit through
   * ordinary mprotect without attempting pkey_mprotect with an absent key. */
  assert(fixture_gvisor_pkey_protects() == 0);
  if (getenv("IRRALLOC_TEST_CLOCK")) {
    struct irralloc_privileged_status snapshot;
    assert(fixture_gvisor_clocks() == 0);
    errno = EDOM;
    assert(irralloc_get_privileged_status(&snapshot) == 0);
    assert(snapshot.enabled == 0 && errno == EDOM);
    assert(fixture_gvisor_clocks() == 0);
    assert(irralloc_enable_privileged(1) == 0 && errno == EDOM);
    assert(fixture_gvisor_clocks() == 1);
    assert(irralloc_get_privileged_status(&snapshot) == 0);
    assert(snapshot.enabled == 1 && snapshot.guard_opt_out == 1 &&
           errno == EDOM);
    assert(fixture_gvisor_clocks() == 2);
  }
}
