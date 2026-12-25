#include <cstdlib>
#include <exception>
#include <iostream>

#include "avro/tests/fixtures/names/user/created.hh"
#include "avro/tests/fixtures/names/user_created.hh"

namespace {

constexpr int kCount = 7;

int Run() {
  dx_names::Creation creation;
  creation.count.set_int(kCount);

  dx_names::Signup signup;
  signup.email.set_string("a@b.test");

  if (creation.count.get_int() != kCount ||
      signup.email.get_string() != "a@b.test") {
    std::cerr << "union value mismatch\n";
    return EXIT_FAILURE;
  }
  return EXIT_SUCCESS;
}

} // namespace

int main() {
  try {
    return Run();
  } catch (const std::exception &error) {
    std::cerr << error.what() << "\n";
    return EXIT_FAILURE;
  }
}
