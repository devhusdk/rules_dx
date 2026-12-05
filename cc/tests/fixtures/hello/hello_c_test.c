// Seed C test; consumer of cc_test.
#include <stdlib.h>

#include "cc/tests/fixtures/hello/hello_c.h"

static void check(int holds) {
  if (!holds) {
    abort();
  }
}

static const int kSum = 5;

int main(void) {
  check(AddC(2, 3) == kSum);
  check(AddC(-1, 1) == 0);
  return 0;
}
