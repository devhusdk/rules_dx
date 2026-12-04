// Configurable C/C++ options fixture: the C++23 request is observable at
// runtime.
#include <cstdlib>

#include "cc/tests/fixtures/copts/cxx23.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

constexpr long kCxx20 = 202002L;
constexpr long kMultidimensionalSubscript = 202211L;

static_assert(__cplusplus >= kCxx20);
static_assert(__cpp_multidimensional_subscript >= kMultidimensionalSubscript);

constexpr long kStandardGap = 5;

int main() {
  Check(DxCxx23Standard() == __cplusplus + kStandardGap);
  return 0;
}
