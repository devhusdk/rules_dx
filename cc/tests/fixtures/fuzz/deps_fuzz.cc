#include <cstddef>
#include <cstdint>

#include "cc/tests/fixtures/fuzz/prefix.h"

extern "C" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
  return has_fuz_prefix(data, size) ? 1 : 0;
}
