// LCOV accounting fixture library; consumer of cc_library.
#include "cc/tests/fixtures/lcov_accounting/accounting.h"

int Add(int lhs, int rhs) {
  return lhs + rhs;
}

bool IsPositive(int value) {
  return value > 0;
}

int ClampNegative(int value) {
  if (value < 0) {
    return -1;
  }
  return value;
}
