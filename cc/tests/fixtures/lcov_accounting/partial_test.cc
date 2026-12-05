// Partial-coverage fixture test; covers PartialAdd and PartialClamp only.
#include <cstdlib>

#include "cc/tests/fixtures/lcov_accounting/partial.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

constexpr int kSum = 5;

int main() {
  Check(PartialAdd(2, 3) == kSum);
  Check(PartialAdd(-1, 1) == 0);
  Check(PartialClamp(4) == 4);
  Check(PartialClamp(-2) == 0);
  return 0;
}
