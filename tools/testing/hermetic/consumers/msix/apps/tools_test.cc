#include <cstdint>
#include <fstream>
#include <iostream>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

struct Arch {
  const char* name;
  std::uint16_t machine;
};

bool ends_with(const std::string& value, const std::string& suffix) {
  return value.size() >= suffix.size() &&
         value.compare(value.size() - suffix.size(), suffix.size(), suffix) == 0;
}

std::vector<unsigned char> read_file(const std::string& path) {
  std::ifstream in(path, std::ios::binary);
  return std::vector<unsigned char>(std::istreambuf_iterator<char>(in),
                                    std::istreambuf_iterator<char>());
}

std::uint32_t le(const std::vector<unsigned char>& bytes, std::size_t at,
                 std::size_t width) {
  std::uint32_t value = 0;
  for (std::size_t i = 0; i < width; ++i) {
    value |= static_cast<std::uint32_t>(bytes[at + i]) << (8 * i);
  }
  return value;
}

}  // namespace

int main(int argc, char** argv) {
  std::string error;
  const std::unique_ptr<rules_cc::cc::runfiles::Runfiles> runfiles(
      rules_cc::cc::runfiles::Runfiles::CreateForTest(&error));
  if (runfiles == nullptr) {
    std::cerr << "runfiles: " << error << "\n";
    return 1;
  }
  const Arch archs[] = {{"x64", 0x8664}, {"arm64", 0xaa64}};
  const char* tools[] = {"makeappx.exe", "signtool.exe"};
  for (const Arch& arch : archs) {
    for (const char* tool : tools) {
      const std::string suffix = std::string("/") + arch.name + "/" + tool;
      std::string found;
      for (int i = 1; i < argc; ++i) {
        const std::string path = argv[i];
        if (ends_with(path, suffix)) {
          found = runfiles->Rlocation(path);
        }
      }
      const std::vector<unsigned char> bytes =
          found.empty() ? std::vector<unsigned char>() : read_file(found);
      if (bytes.size() < 64 || bytes[0] != 'M' || bytes[1] != 'Z') {
        std::cerr << arch.name << " " << tool
                  << " is missing or not a PE file\n";
        return 1;
      }
      const std::uint32_t header = le(bytes, 60, 4);
      if (static_cast<std::size_t>(header) + 6 > bytes.size()) {
        std::cerr << arch.name << " " << tool << " has a truncated PE header\n";
        return 1;
      }
      const std::uint32_t machine = le(bytes, header + 4, 2);
      if (machine != arch.machine) {
        std::cerr << arch.name << " " << tool << " has machine " << std::hex
                  << machine << ", want " << arch.machine << "\n";
        return 1;
      }
    }
  }
  std::cout << "tools_test: x64 and arm64 makeappx and signtool are PE files "
               "for their arch\n";
  return 0;
}
