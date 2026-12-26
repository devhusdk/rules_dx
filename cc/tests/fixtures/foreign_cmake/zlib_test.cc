#include <zconf.h>
#include <zlib.h>

#include <array>
#include <cstddef>
#include <string_view>

namespace {
constexpr std::string_view kVersion = "1.4";
constexpr std::size_t kSize = 64;

bool round_trips() {
  std::array<Bytef, kSize> input{};
  input.fill('h');
  std::array<Bytef, kSize> packed{};
  uLongf packed_size = kSize;
  if (compress(packed.data(), &packed_size, input.data(), kSize) != Z_OK ||
      packed_size >= kSize) {
    return false;
  }
  std::array<Bytef, kSize> unpacked{};
  uLongf unpacked_size = kSize;
  return uncompress(unpacked.data(), &unpacked_size, packed.data(),
                    packed_size) == Z_OK &&
         unpacked_size == kSize && unpacked == input;
}
} // namespace

int main() {
  const bool same_version =
      kVersion == zlibVersion() && kVersion == ZLIB_VERSION;
  return same_version && round_trips() ? 0 : 1;
}
