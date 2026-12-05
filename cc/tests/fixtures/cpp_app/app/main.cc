#include <cstdlib>
#include <exception>
#include <filesystem>
#include <iostream>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

#include "cc/tests/fixtures/cpp_app/app/report.h"
#include "cc/tests/fixtures/cpp_app/core/menu.h"
#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

std::string from_invoking_directory(const std::string &path) {
  const char *base = std::getenv("BUILD_WORKING_DIRECTORY");
  if (base == nullptr || std::filesystem::path(path).is_absolute()) {
    return path;
  }
  return (std::filesystem::path(base) / path).string();
}

int run(const std::vector<std::string> &args) {
  using rules_cc::cc::runfiles::Runfiles;
  std::string path;
  if (args.size() > 1) {
    path = from_invoking_directory(args.at(1));
  } else {
    std::string error;
    std::unique_ptr<Runfiles> runfiles(
        Runfiles::Create(args.at(0), BAZEL_CURRENT_REPOSITORY, &error));
    if (runfiles == nullptr) {
      std::cerr << "pantry: " << error << "\n";
      return 3;
    }
    path = runfiles->Rlocation(MENU_RLOCATION);
  }
  std::cout << pantry::render_report(pantry::load_menu(path));
  return 0;
}

} // namespace

int main(int argc, char **argv) {
  try {
    return run(std::vector<std::string>(argv, std::next(argv, argc)));
  } catch (const std::exception &e) {
    std::cerr << "pantry: " << e.what() << "\n";
  } catch (...) {
    std::cerr << "pantry: unknown error\n";
  }
  return 4;
}
