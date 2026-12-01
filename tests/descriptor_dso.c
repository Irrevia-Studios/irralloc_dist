#include "irralloc.h"
static const struct typed_alloc_descriptor_v1 descriptor = {
    .abi_version = 1,
    .flags = 1,
    .identity = {[0] = 0xa3, [31] = 0x19},
    .object_size = 16,
    .object_alignment = 8,
    .canonical_type = "module-owned-canonical-text"};
const struct typed_alloc_descriptor_v1 *module_descriptor(void) {
  return &descriptor;
}
