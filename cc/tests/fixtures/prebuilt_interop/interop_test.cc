// Prebuilt interop fixture test; STL plus exceptions plus RTTI plus ownership.
#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

#include "cc/tests/fixtures/prebuilt_interop/interop.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

namespace {

constexpr double kRadius = 2.0;

class Disc : public Circle {
public:
  Disc() : Circle(kRadius) {}
};

void check() {
  Check(Join({"a", "b", "c"}) == "a,b,c");
  Check(Join({}).empty());
  const auto owned = MakeCircle(kRadius);
  Check(owned != nullptr);
  Check(IsCircle(owned.get()));
  Check(Describe(owned.get()) == "circle");
  bool threw = false;
  try {
    (void)Describe(nullptr);
  } catch (const std::invalid_argument &) {
    threw = true;
  }
  Check(threw);
  Check(!IsCircle(nullptr));
  const Disc disc;
  Check(IsCircle(&disc));
  Check(disc.radius() > 0.0);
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
