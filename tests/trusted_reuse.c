/* Deliberate writes after free test zero scanning without corrupting canaries.
 * Run with sampling and slot quarantine disabled, keeping the slab occupied.
 */
#include "irralloc.h"
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
  assert(argc == 3);
  assert(argv[2][0] >= '0' && argv[2][0] <= '7' && argv[2][1] == '\0');
  const uint32_t mask = (uint32_t)(argv[2][0] - '0');
  struct typed_alloc_descriptor_v1 d = {
      .abi_version = 1, .flags = TYPED_ALLOC_KNOWN, .identity = {0xa9, 0x67}};
  assert(__typed_alloc_v1_register_access_assurances(&d, mask) == 0);
  void *held[64];
  for (unsigned i = 0; i < 64; ++i) {
    held[i] = __typed_alloc_v1_malloc(&d, 500);
    assert(held[i]);
  }
  unsigned char *p = held[0];
  const int zero = strcmp(argv[1], "zero") == 0;
  const int opt_out = strcmp(argv[1], "opt-out") == 0;
  if (opt_out)
    assert(irralloc_enable_privileged_with_flags(
               IRRALLOC_PRIVILEGED_GUARD_OPT_OUT |
               IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT) == 0);
  for (unsigned attempt = 0; attempt < 64u * TEST_TRUSTED_CANARY_SAMPLE_RATE;
       ++attempt) {
    memset(p, 0x51, 500);
    __typed_alloc_v1_free(&d, p);
    for (unsigned i = 0; i < 500; ++i)
      assert(p[i] == 0); /* Explicit post-free fixture observation. */
    if (zero)
      return 0;
    p[0] = 0x73; /* Deliberately false lifetime/coverage claim. */
    unsigned char *q = __typed_alloc_v1_malloc(&d, 500);
    assert(q == p); /* It is the only vacant slot in the occupied slab. */
    p = q;
  }
  abort(); /* Exhaustion without the WAF diagnostic is not success. */
}
