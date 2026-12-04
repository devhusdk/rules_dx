// cc_test that keeps a private header in srcs.
#include <cstdlib>

#include "cc/tests/fixtures/hello/private_helper.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main() {
  DX_CHECK(Twice(2) == 4);
  DX_CHECK(Twice(-3) == -6);
  return 0;
}
