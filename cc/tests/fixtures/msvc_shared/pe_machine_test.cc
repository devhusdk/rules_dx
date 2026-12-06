// Reads this executable's own PE header and checks the target machine type.
#include <stdlib.h>

#include <cstddef>
#include <cstdint>
#include <fstream>
#include <iomanip>
#include <ios>
#include <iostream>
#include <iterator>
#include <vector>

namespace {

// IMAGE_FILE_MACHINE_* values from the PE specification.
#ifdef _M_ARM64
constexpr std::uint32_t kExpected = 0xAA64;
#else
#ifdef _M_X64
constexpr std::uint32_t kExpected = 0x8664;
#else
#error "unexpected target"
#endif
#endif

// The DOS header stores the offset of the NT headers at 0x3C; the COFF file
// header follows the four byte "PE\0\0" signature and starts with Machine.
constexpr std::size_t kNtOffsetField = 0x3C;
constexpr std::size_t kNtOffsetWidth = 4;
constexpr std::size_t kSignatureWidth = 4;
constexpr std::size_t kMachineWidth = 2;
constexpr unsigned kBitsPerByte = 8;

auto run() -> int {
  char* path = nullptr;
  if (_get_pgmptr(&path) != 0 || path == nullptr) {
    return 2;
  }
  std::ifstream image(path, std::ios::binary);
  const std::vector<unsigned char> bytes((std::istreambuf_iterator<char>(image)),
                                         std::istreambuf_iterator<char>());
  // Little-endian read of `width` bytes at `offset`; throws if out of range.
  const auto read_le = [&bytes](std::size_t offset,
                                std::size_t width) -> std::uint32_t {
    std::uint32_t value = 0;
    for (std::size_t index = 0; index < width; ++index) {
      value |= static_cast<std::uint32_t>(bytes.at(offset + index))
               << (kBitsPerByte * index);
    }
    return value;
  };
  const std::uint32_t nt_offset = read_le(kNtOffsetField, kNtOffsetWidth);
  const std::uint32_t machine =
      read_le(nt_offset + kSignatureWidth, kMachineWidth);
  std::cout << "Machine=0x" << std::hex << std::uppercase << std::setw(4)
            << std::setfill('0') << machine << '\n';
  return machine == kExpected ? 0 : 1;
}

}  // namespace

auto main() -> int {
  try {
    return run();
  } catch (...) {
    return 3;
  }
}
