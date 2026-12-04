// Configurable C/C++ options fixture: the C++23 request is observable at
// runtime.
#include <cstdlib>

#include "cc/tests/fixtures/copts/cxx23.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

constexpr long kCxx20 = 202002L;
constexpr long kMultidimensionalSubscript = 202211L;

static_assert(__cplusplus >= kCxx20);
static_assert(__cpp_multidimensional_subscript >= kMultidimensionalSubscript);

int main() {
  DX_CHECK(DxCxx23Standard() == static_cast<long>(__cplusplus) + 5);
  return 0;
}
