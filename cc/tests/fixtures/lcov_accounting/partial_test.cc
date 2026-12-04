// Partial-coverage fixture test; covers PartialAdd and PartialClamp only.
#include <cstdlib>

#include "cc/tests/fixtures/lcov_accounting/partial.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main() {
  DX_CHECK(PartialAdd(2, 3) == 5);
  DX_CHECK(PartialAdd(-1, 1) == 0);
  DX_CHECK(PartialClamp(4) == 4);
  DX_CHECK(PartialClamp(-2) == 0);
  return 0;
}
