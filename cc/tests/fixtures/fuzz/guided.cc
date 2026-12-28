#include <cstddef>
#include <cstdint>
#include <cstdlib>

extern "C" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
  if (size < 4) {
    return 0;
  }
  if (data[0] != 'F') {
    return 0;
  }
  if (data[1] != 'U') {
    return 0;
  }
  if (data[2] != 'Z') {
    return 0;
  }
  if (data[3] != 'Z') {
    return 0;
  }
  std::abort();
}
