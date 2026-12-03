// ring-style C/assembly shape stub.
#include "cc/tests/fixtures/linux_corpus/ring.h"

#include <stddef.h>

enum {
  DIGEST_BYTES = 32,
  DIGEST_HEX_LEN = 64,
  NIBBLE_COUNT = 16,
  NIBBLE_BITS = 4,
  SECOND_NIBBLE_OFFSET = 3,
};

static const unsigned long long HASH_SEED = 1099511628211ULL;
static const unsigned long long HASH_MULTIPLIER = 31ULL;
static const unsigned NIBBLE_MASK = 0xFU;

int dx_ring_hash(const char *input, char *out_hex) {
  static const char kHex[] = "0123456789abcdef";
  unsigned long long hash = HASH_SEED;
  if (input == NULL || out_hex == NULL) {
    return 1;
  }
  while (*input != '\0') {
    hash += (unsigned long long)(unsigned char)(*input);
    hash *= HASH_MULTIPLIER;
    ++input;
  }
  for (size_t i = 0; i < DIGEST_BYTES; ++i) {
    const size_t first = NIBBLE_BITS * (i % NIBBLE_COUNT);
    const size_t second =
        NIBBLE_BITS * ((i + SECOND_NIBBLE_OFFSET) % NIBBLE_COUNT);
    out_hex[i * 2] = kHex[(hash >> first) & NIBBLE_MASK];
    out_hex[(i * 2) + 1] = kHex[(hash >> second) & NIBBLE_MASK];
  }
  out_hex[DIGEST_HEX_LEN] = '\0';
  return 0;
}

// Stands in for the assembly fast path; the dialect plus target-libs
// requirement is pinned, the C closure is proven here.
int dx_ring_asm_add(int lhs, int rhs) { return lhs + rhs; }
