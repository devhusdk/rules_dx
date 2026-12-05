#include "digest.h"

#include <stddef.h>
#include <stdint.h>

static const uint32_t FNV_OFFSET_BASIS = 2166136261U;
static const uint32_t FNV_PRIME = 16777619U;

uint32_t ledger_digest(const uint8_t *bytes, size_t count) {
  uint32_t hash = FNV_OFFSET_BASIS;
  for (size_t i = 0; i < count; i++) {
    hash ^= bytes[i];
    hash *= FNV_PRIME;
  }
  return hash;
}
