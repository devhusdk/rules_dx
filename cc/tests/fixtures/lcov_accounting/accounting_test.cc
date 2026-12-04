// LCOV accounting fixture test; fully covered with no ignores.
#include <cstdlib>

#include "cc/tests/fixtures/lcov_accounting/accounting.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main() {
  DX_CHECK(Add(2, 3) == 5);
  DX_CHECK(Add(-1, 1) == 0);
  DX_CHECK(Double(3) == 6);
  DX_CHECK(IsPositive(1));
  DX_CHECK(!IsPositive(-1));
  DX_CHECK(!IsPositive(0));
  DX_CHECK(ClampNegative(5) == 5);
  DX_CHECK(ClampNegative(0) == 0);
  DX_CHECK(ClampNegative(-3) == -1);
  return 0;
}
