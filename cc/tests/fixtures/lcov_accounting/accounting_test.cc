// LCOV accounting fixture test; fully covered with no ignores.
#include <cstdlib>

#include "cc/tests/fixtures/lcov_accounting/accounting.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

constexpr int kSum = 5;
constexpr int kTwiceThree = 6;

int main() {
  Check(Add(2, 3) == kSum);
  Check(Add(-1, 1) == 0);
  Check(Double(3) == kTwiceThree);
  Check(IsPositive(1));
  Check(!IsPositive(-1));
  Check(!IsPositive(0));
  Check(ClampNegative(kSum) == kSum);
  Check(ClampNegative(0) == 0);
  Check(ClampNegative(-3) == -1);
  return 0;
}
