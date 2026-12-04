// Warning-policy fixture: plain C test source.
#include <stdlib.h>

#include "cc/tests/fixtures/copts/strict.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main(void) {
  DX_CHECK(DxStrictTotal(3) == 6);
  DX_CHECK(DxStrictTotal(-3) == 3);
  return 0;
}
