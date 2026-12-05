// Warning-policy fixture: plain C test source.
#include <stdlib.h>

#include "cc/tests/fixtures/copts/strict.h"

static void check(int holds) {
  if (!holds) {
    abort();
  }
}

static const int kTotal = 6;

int main(void) {
  check(DxStrictTotal(3) == kTotal);
  check(DxStrictTotal(-3) == 3);
  return 0;
}
