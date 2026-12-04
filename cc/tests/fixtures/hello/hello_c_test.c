// Seed C test; consumer of cc_test.
#include <stdlib.h>

#include "cc/tests/fixtures/hello/hello_c.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main(void) {
  DX_CHECK(AddC(2, 3) == 5);
  DX_CHECK(AddC(-1, 1) == 0);
  return 0;
}
