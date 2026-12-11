#include <cstdlib>
#include <exception>
#include <fstream>
#include <iostream>
#include <iterator>
#include <memory>
#include <string>

#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

struct Result {
  int code;
  std::string out;
};

std::string trimmed(std::string text) {
  while (!text.empty() && (text.back() == '\n' || text.back() == '\r')) {
    text.pop_back();
  }
  return text;
}

std::string slurp(const std::string &path) {
  std::ifstream in(path, std::ios::binary);
  return trimmed(std::string((std::istreambuf_iterator<char>(in)),
                             std::istreambuf_iterator<char>()));
}

Result capture(const std::string &command, const std::string &out_path) {
  const std::string full =
#ifdef _WIN32
      "\"" + command + " > \"" + out_path + "\"\"";
#else
      command + " > \"" + out_path + "\"";
#endif
  const int status = std::system(full.c_str());
#ifdef _WIN32
  const int code = status;
#else
  const unsigned raw = static_cast<unsigned>(status);
  const int code = (raw & 0x7fU) == 0U ? static_cast<int>(raw >> 8U) : -1;
#endif
  return {code, slurp(out_path)};
}

int run_test(int argc, const char *const *argv) {
  if (argc != 2) {
    std::cerr << "usage: output_test CUDA_APP\n";
    return 1;
  }
  std::string error;
  const std::unique_ptr<rules_cc::cc::runfiles::Runfiles> runfiles(
      rules_cc::cc::runfiles::Runfiles::CreateForTest(&error));
  if (runfiles == nullptr) {
    std::cerr << "runfiles: " << error << "\n";
    return 1;
  }
  const std::string bin = runfiles->Rlocation(argv[1]);
  const char *tmp = std::getenv("TEST_TMPDIR");
  if (bin.empty() || tmp == nullptr) {
    std::cerr << "missing cuda_app binary or TEST_TMPDIR\n";
    return 1;
  }
  const Result got =
      capture("\"" + bin + "\"", std::string(tmp) + "/stdout.txt");
  const std::string want = "cuda-app n=4096 add=25159680 stencil=75466755";
  if (got.code != 0 || trimmed(got.out) != want) {
    std::cerr << "FAIL: " << bin << " -> " << got.code << " '"
              << trimmed(got.out) << "' (want 0 '" << want << "')\n";
    return 1;
  }
  return 0;
}

} // namespace

int main(int argc, const char *const *argv) {
  try {
    return run_test(argc, argv);
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
