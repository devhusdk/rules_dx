#include "swift/tests/fixtures/cxx_link/parts.h"

#include <zconf.h>
#include <zlib.h>

#include <algorithm>
#include <string>
#include <variant>
#include <vector>

int sorted_first(int first, int second) {
  std::vector<int> values = {first, second};
  std::sort(values.begin(), values.end());
  return values.front();
}

int variant_is_rejected() {
  const std::variant<int, std::string> value = 1;
  try {
    return static_cast<int>(std::get<std::string>(value).size());
  } catch (const std::bad_variant_access &) {
    return 1;
  }
}

unsigned long zlib_checksum() {
  const std::vector<Bytef> digits = {'1', '2', '3', '4', '5',
                                     '6', '7', '8', '9'};
  return crc32(0, digits.data(), static_cast<uInt>(digits.size()));
}
