// Prebuilt interop fixture test; STL plus exceptions plus RTTI plus ownership.
#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

#include "cc/tests/fixtures/prebuilt_interop/interop.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

namespace {

constexpr double kRadius = 2.0;

void check() {
  DX_CHECK(Join({"a", "b", "c"}) == "a,b,c");
  DX_CHECK(Join({}).empty());
  const auto owned = MakeCircle(kRadius);
  DX_CHECK(owned != nullptr);
  DX_CHECK(IsCircle(owned.get()));
  DX_CHECK(Describe(owned.get()) == "circle");
  bool threw = false;
  try {
    (void)Describe(nullptr);
  } catch (const std::invalid_argument &) {
    threw = true;
  }
  DX_CHECK(threw);
  DX_CHECK(!IsCircle(nullptr));
}

} // namespace

int main() {
  try {
    check();
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
  return 0;
}
