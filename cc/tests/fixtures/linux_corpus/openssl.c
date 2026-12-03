// OpenSSL shape stub with declared build tools.
#include "cc/tests/fixtures/linux_corpus/openssl.h"

#include <stddef.h>

enum {
  OPENSSL_VERSION = 30000000,
  DIGEST_BYTES = 32,
  DIGEST_HEX_LEN = 64,
  NIBBLE_COUNT = 16,
  NIBBLE_BITS = 4,
  SECOND_NIBBLE_OFFSET = 7,
};

static const unsigned long long FNV_OFFSET = 1469598103934665603ULL;
static const unsigned long long FNV_PRIME = 1099511628211ULL;
static const unsigned NIBBLE_MASK = 0xFU;

int dx_openssl_version(void) { return OPENSSL_VERSION; }

int dx_openssl_digest(const char *input, char *out_hex) {
  static const char kHex[] = "0123456789abcdef";
  unsigned long long hash = FNV_OFFSET;
  if (input == NULL || out_hex == NULL) {
    return 1;
  }
  while (*input != '\0') {
    hash ^= (unsigned long long)(unsigned char)(*input);
    hash *= FNV_PRIME;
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
