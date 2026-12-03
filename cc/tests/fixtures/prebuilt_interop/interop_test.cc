// Prebuilt interop fixture test; STL plus exceptions plus RTTI plus ownership.
#include <cassert>
#include <exception>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

#include "cc/tests/fixtures/prebuilt_interop/interop.h"

namespace {

constexpr double kRadius = 2.0;

void check() {
  assert(Join({"a", "b", "c"}) == "a,b,c");
  assert(Join({}).empty());
  const auto owned = MakeCircle(kRadius);
  assert(owned != nullptr);
  assert(IsCircle(owned.get()));
  assert(Describe(owned.get()) == "circle");
  bool threw = false;
  try {
    (void)Describe(nullptr);
  } catch (const std::invalid_argument &) {
    threw = true;
  }
  assert(threw);
  assert(!IsCircle(nullptr));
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
