#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <filesystem>
#include <fstream>
#include <ios>
#include <string>
#include <string_view>
#include <vector>

extern "C" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size);

namespace {

constexpr std::string_view kRunsFlag = "-runs=";
constexpr std::string_view kTimeFlag = "-max_total_time=";
constexpr const char *kCannotFuzz =
    "fuzz_driver: this binary links no libFuzzer, so it cannot fuzz a corpus "
    "directory or run for a time. It replays input files and runs -runs=N "
    "random inputs.\n";
constexpr int kDecimalBase = 10;
constexpr size_t kInputSizeLimit = 64;
constexpr uint32_t kSeed = 12345U;
constexpr uint32_t kMultiplier = 1664525U;
constexpr uint32_t kIncrement = 1013904223U;
constexpr unsigned kTopByteShift = 24U;

auto parse_runs(const std::string &text) -> long {
  char *end = nullptr;
  const long runs = std::strtol(text.c_str(), &end, kDecimalBase);
  return !text.empty() && *end == '\0' && runs > 0 ? runs : 0;
}

auto read_file(const std::string &path, std::vector<uint8_t> &bytes) -> bool {
  std::ifstream stream(path, std::ios::binary);
  char byte = 0;
  while (stream.get(byte)) {
    bytes.push_back(static_cast<uint8_t>(byte));
  }
  return stream.eof() && !stream.bad();
}

auto run(const std::vector<std::string> &args) -> int {
  long runs = 0;
  bool ran_file = false;
  for (const std::string &arg : args) {
    if (arg.rfind(kRunsFlag, 0) == 0) {
      runs = parse_runs(arg.substr(kRunsFlag.size()));
      if (runs == 0) {
        const std::string error =
            "fuzz_driver: " + arg + " needs a positive number\n";
        (void)std::fputs(error.c_str(), stderr);
        return 1;
      }
    } else if (arg.rfind(kTimeFlag, 0) == 0 ||
               std::filesystem::is_directory(arg)) {
      (void)std::fputs(kCannotFuzz, stderr);
      return 1;
    } else if (arg.rfind('-', 0) != 0) {
      std::vector<uint8_t> bytes;
      if (!read_file(arg, bytes)) {
        const std::string error = "fuzz_driver: cannot read " + arg + "\n";
        (void)std::fputs(error.c_str(), stderr);
        return 1;
      }
      LLVMFuzzerTestOneInput(bytes.data(), bytes.size());
      ran_file = true;
    }
  }
  uint32_t state = kSeed;
  for (long iteration = 0; iteration < runs; ++iteration) {
    std::vector<uint8_t> input(static_cast<size_t>(iteration) %
                               kInputSizeLimit);
    for (uint8_t &byte : input) {
      state = (state * kMultiplier) + kIncrement;
      byte = static_cast<uint8_t>(state >> kTopByteShift);
    }
    LLVMFuzzerTestOneInput(input.data(), input.size());
  }
  if (!ran_file && runs == 0) {
    (void)std::fputs("fuzz_driver: pass -runs=N or input files\n", stderr);
    return 1;
  }
  return 0;
}

} // namespace

auto main(int argc, char *const *argv) -> int {
  try {
    return run(std::vector<std::string>(argv + 1, argv + argc));
  } catch (const std::exception &error) {
    (void)std::fputs(error.what(), stderr);
    return 1;
  }
}
