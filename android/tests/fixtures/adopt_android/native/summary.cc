#include "summary.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

extern "C" {
size_t adopt_word_count(const uint8_t *ptr, size_t len);
uint32_t adopt_adler32(const uint8_t *ptr, size_t len);
}

namespace adopt {

namespace {
constexpr std::size_t kLineCapacity = 64;
} // namespace

std::string Summarize(const std::string &text) {
  const std::vector<uint8_t> data(text.begin(), text.end());
  std::array<char, kLineCapacity> line{};
  (void)std::snprintf(line.data(), line.size(), "words=%zu adler32=%08x",
                      adopt_word_count(data.data(), data.size()),
                      adopt_adler32(data.data(), data.size()));
  return {line.data()};
}

} // namespace adopt
