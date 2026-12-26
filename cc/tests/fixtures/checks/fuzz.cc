#include <cstddef>
#include <cstdint>

#include "cc/tests/fixtures/checks/twice.h"

extern "C" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
  return size > 0 && Twice(data[0]) % 2 != 0 ? 1 : 0;
}
