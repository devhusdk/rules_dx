#include <exception>
#include <fstream>
#include <iostream>
#include <memory>
#include <sstream>
#include <string>
#include <string_view>

#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

auto print_runfile(const std::string &self, std::string_view path) -> int {
  using rules_cc::cc::runfiles::Runfiles;
  std::string error;
  const std::unique_ptr<Runfiles> runfiles(
      Runfiles::Create(self, BAZEL_CURRENT_REPOSITORY, &error));
  if (runfiles == nullptr) {
    std::cerr << error << '\n';
    return 1;
  }
  const std::ifstream data(runfiles->Rlocation(std::string(path)));
  if (!data) {
    std::cerr << "cannot open " << path << '\n';
    return 1;
  }
  std::stringstream content;
  content << data.rdbuf();
  std::cout << content.str();
  return 0;
}

} // namespace

int main(int argc, char *const *argv) {
  if (argc < 2) {
    std::cerr << "usage: runfiles_main <runfile>\n";
    return 1;
  }
  try {
    return print_runfile(argv[0], argv[1]);
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
