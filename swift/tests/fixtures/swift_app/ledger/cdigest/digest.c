#include "digest.h"

#include <stdint.h>

static const uint32_t FNV_PRIME = 16777619U;

uint32_t ledger_digest_step(uint32_t digest, uint8_t byte) {
  return (digest ^ byte) * FNV_PRIME;
}
