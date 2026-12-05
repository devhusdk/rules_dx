// Configurable C/C++ options fixture: the requested C++ standard is never
// translated down.
#include "cc/tests/fixtures/copts/cxx23.h"
#if __cplusplus < 202002L
#error "the requested C++ standard was translated down"
#endif

#ifndef __cpp_multidimensional_subscript
#error "the C++23 multidimensional subscript operator is unavailable"
#endif

namespace {

constexpr int kStoredValue = 5;

class DxGrid {
public:
  int &operator[](int row, int column) {
    return row == column ? diagonal_ : off_diagonal_;
  }

private:
  int diagonal_{};
  int off_diagonal_{};
};

} // namespace

long DxCxx23Standard() {
  DxGrid grid;
  grid[1, 1] = kStoredValue;
  return __cplusplus + grid[1, 1];
}
