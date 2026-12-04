// Seed C++ test; consumer of cc_test.
#include <cstdlib>

#include "cc/tests/fixtures/hello/hello.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

constexpr int kSum = 5;

int main() {
  Check(Add(2, 3) == kSum);
  Check(Add(-1, 1) == 0);
  return 0;
}
