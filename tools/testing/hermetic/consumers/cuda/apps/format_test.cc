#include <cstdlib>
#include <fstream>
#include <iterator>
#include <exception>
#include <iostream>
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
  if (argc < 4) {
    std::cerr << "FAIL: no sources to check\n";
    return 1;
  }
  std::string error;
  const std::unique_ptr<rules_cc::cc::runfiles::Runfiles> runfiles(
      rules_cc::cc::runfiles::Runfiles::CreateForTest(&error));
  if (runfiles == nullptr) {
    std::cerr << "runfiles: " << error << "\n";
    return 1;
  }
  const std::string tool = runfiles->Rlocation(argv[1]);
  const std::string style = runfiles->Rlocation(argv[2]);
  const char *tmp = std::getenv("TEST_TMPDIR");
  if (tmp == nullptr) {
    std::cerr << "missing TEST_TMPDIR\n";
    return 1;
  }
  const std::string out_path = std::string(tmp) + "/stdout.txt";
  int failures = 0;
  for (int i = 3; i < argc; ++i) {
    const std::string src = runfiles->Rlocation(argv[i]);
    const Result got = capture("\"" + tool + "\" \"--style=file:" + style +
                               "\" --dry-run --Werror \"" + src + "\" 2>&1",
                               out_path);
    if (got.code != 0) {
      std::cerr << got.out;
      ++failures;
    }
  }
  return failures;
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
