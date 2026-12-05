// cc_test that keeps a private header in srcs.
#include <cstdlib>

#include "cc/tests/fixtures/hello/private_helper.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

constexpr int kTwiceThree = 6;

int main() {
  Check(Twice(2) == 4);
  Check(Twice(-3) == -kTwiceThree);
  return 0;
}
