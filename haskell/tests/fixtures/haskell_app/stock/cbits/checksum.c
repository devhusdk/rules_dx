#include "checksum.h"

#include <stddef.h>
#include <stdint.h>

enum {
  ADLER_MODULUS = 65521,
  ADLER_HIGH_SHIFT = 16,
};

/* Adler-32 over the given bytes. */
uint32_t stock_checksum(const char *data, size_t len) {
  uint32_t low = 1;
  uint32_t high = 0;
  for (size_t idx = 0; idx < len; idx++) {
    low = (low + (unsigned char)data[idx]) % ADLER_MODULUS;
    high = (high + low) % ADLER_MODULUS;
  }
  return (high << (uint32_t)ADLER_HIGH_SHIFT) | low;
}
