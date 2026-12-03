// Configurable C/C++ options fixture: the C++23 request is observable at
// runtime.
#include <cassert>

#include "cc/tests/fixtures/copts/cxx23.h"

constexpr long kCxx20 = 202002L;
constexpr long kMultidimensionalSubscript = 202211L;

static_assert(__cplusplus >= kCxx20);
static_assert(__cpp_multidimensional_subscript >= kMultidimensionalSubscript);

int main() {
  assert(DxCxx23Standard() == static_cast<long>(__cplusplus) + 5);
  return 0;
}
