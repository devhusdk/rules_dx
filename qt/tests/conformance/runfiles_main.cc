#include <cstdio>
#include <exception>
#include <fstream>
#include <iostream>
#include <memory>
#include <sstream>
#include <string>

#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

int run(int argc, char *const *argv) {
  using rules_cc::cc::runfiles::Runfiles;
  std::string error;
  const std::unique_ptr<Runfiles> runfiles(
      Runfiles::Create(argv[0], BAZEL_CURRENT_REPOSITORY, &error));
  if (runfiles == nullptr || argc < 2) {
    std::cerr << error << "\n";
    return 1;
  }
  const std::ifstream data(runfiles->Rlocation(argv[1]));
  if (!data) {
    std::cerr << "cannot open " << argv[1] << "\n";
    return 1;
  }
  std::stringstream content;
  content << data.rdbuf();
  std::cout << content.str();
  return 0;
}

} // namespace

int main(int argc, char *const *argv) {
  try {
    return run(argc, argv);
  } catch (const std::exception &e) {
    (void)std::fputs(e.what(), stderr);
    (void)std::fputc('\n', stderr);
  } catch (...) {
    (void)std::fputs("unknown error\n", stderr);
  }
  return 1;
}
