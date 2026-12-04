// Seed C++ test; consumer of cc_test.
#include <cstdlib>

#include "cc/tests/fixtures/hello/hello.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main() {
  DX_CHECK(Add(2, 3) == 5);
  DX_CHECK(Add(-1, 1) == 0);
  return 0;
}
