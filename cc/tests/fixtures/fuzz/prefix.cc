#include "cc/tests/fixtures/fuzz/prefix.h"

#include <cstddef>
#include <cstdint>

bool has_fuz_prefix(const uint8_t *data, size_t size) {
  return size >= 3 && data[0] == 'f' && data[1] == 'u' && data[2] == 'z';
}
