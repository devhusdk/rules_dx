#include "native_cpp/shapes.h"

#include <cassert>
#include <cmath>
#include <string_view>

namespace {

constexpr double kTolerance = 1e-9;

bool AreaIs(std::string_view shape, double expected) noexcept {
  return std::fabs(Area(shape) - expected) < kTolerance;
}

} // namespace

int main() {
  assert(AreaIs("square", kSquareArea));
  assert(AreaIs("triangle", kTriangleArea));
  assert(AreaIs("unknown", kUnknownArea));
  return 0;
}
