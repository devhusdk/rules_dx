#include "summary.h"

#include <cstddef>
#include <cstdint>
#include <iomanip>
#include <ios>
#include <sstream>
#include <string>
#include <vector>

extern "C" {
size_t adopt_word_count(const uint8_t *ptr, size_t len);
uint32_t adopt_adler32(const uint8_t *ptr, size_t len);
}

namespace adopt {

namespace {
constexpr int kAdlerWidth = 8;
} // namespace

std::string Summarize(const std::string &text) {
  const std::vector<uint8_t> data(text.begin(), text.end());
  std::ostringstream out;
  out << "words=" << adopt_word_count(data.data(), data.size())
      << " adler32=" << std::hex << std::setfill('0') << std::setw(kAdlerWidth)
      << adopt_adler32(data.data(), data.size());
  return out.str();
}

} // namespace adopt
