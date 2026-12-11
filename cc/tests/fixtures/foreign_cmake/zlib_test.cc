#include <zconf.h>
#include <zlib.h>

#include <cstring>
#include <string>
#include <vector>

int main() {
  if (std::string(zlibVersion()) != "1.4") return 1;
  if (std::string(ZLIB_VERSION) != "1.4") return 2;

  const char input[] = "hello hello hello hello hello hello";
  uLong input_size = sizeof(input);
  uLongf packed_size = compressBound(input_size);
  std::vector<Bytef> packed(packed_size);
  if (compress(packed.data(), &packed_size, reinterpret_cast<const Bytef*>(input), input_size) != Z_OK) return 3;

  uLongf unpacked_size = input_size;
  std::vector<Bytef> unpacked(unpacked_size);
  if (uncompress(unpacked.data(), &unpacked_size, packed.data(), packed_size) != Z_OK) return 4;
  if (unpacked_size != input_size || std::memcmp(unpacked.data(), input, input_size) != 0) return 5;
  return 0;
}
