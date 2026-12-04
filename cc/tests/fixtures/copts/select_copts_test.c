// Configurable C/C++ options fixture: the selected C copts reach the test
// compile.
#include <stdlib.h>

#include "cc/tests/fixtures/copts/select_copts.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

#if !defined(DX_SELECTED_DEFAULT) && !defined(DX_SELECTED_MACOS)
#error "select-valued test copts did not reach the C compile"
#endif

int main(void) {
  DX_CHECK(DxSelectCoptsSum(1) == 2);
  return 0;
}
