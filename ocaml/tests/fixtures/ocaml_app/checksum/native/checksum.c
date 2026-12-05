#include <stdint.h>

#include "ocaml/tests/fixtures/ocaml_app/checksum/native/checksum.h"

enum { FNV_PRIME = 16777619 };

static const uintptr_t HASH_MASK = 0xffffffffU;

intptr_t dx_checksum_step(intptr_t hash, intptr_t byte) {
  const uintptr_t mixed = ((uintptr_t)hash ^ (uintptr_t)byte) * FNV_PRIME;
  return (intptr_t)(mixed & HASH_MASK);
}
