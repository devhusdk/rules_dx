#include <cstdlib>
#include <exception>
#include <fstream>
#include <iostream>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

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
    std::cerr << "usage: exit_codes_test MANIFEST\n";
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
    std::cerr << "missing manifest binary or TEST_TMPDIR\n";
    return 1;
  }
  const std::string err_path = std::string(tmp) + "/stderr.txt";
  const std::string out_path = std::string(tmp) + "/stdout.txt";
  const std::string report = "lamp 4 x 1250 = 5000\n"
                             "cable 12 x 199 = 2388\n"
                             "fuse 0 x 35 = 0\n"
                             "total 7388\n"
                             "schema 2\n"
                             "digest 2d2cd74489c77bdd";
  const std::string usage = "usage: manifest [report | get NAME]";
  struct Case {
    std::string args;
    int code;
    std::string out;
    std::string err;
  };
  const std::vector<Case> cases = {
      {"", 0, report, ""},
      {" report", 0, report, ""},
      {" get cable", 0, "cable 12 @ 199", ""},
      {" get bulb", 4, "", "manifest: no item bulb"},
      {" sell", 2, "", usage},
      {" get", 2, "", usage},
  };
  int failures = 0;
  for (const Case &c : cases) {
    std::string command = "\"";
    command.append(bin).append("\"").append(c.args);
    command.append(" 2> \"").append(err_path).append("\"");
    const Result got = capture(command, out_path);
    const std::string err = slurp(err_path);
    if (got.code != c.code || trimmed(got.out) != c.out || err != c.err) {
      std::cerr << "FAIL:" << c.args << " -> " << got.code << " '"
                << trimmed(got.out) << "' '" << err << "' (want " << c.code
                << " '" << c.out << "' '" << c.err << "')\n";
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
