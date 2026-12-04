// Strict generation fixture test; test-owned shape.
// Test-only references ride this handwritten cc_test, never the production
// library: *_test sources never enter the generated library.
#include <cstdlib>

#include "cc/tests/fixtures/strict_generation/strict.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main() {
  try {
    DX_CHECK(StrictGreet("world") == "strict hello world");
  } catch (...) {
    return 1;
  }
  return 0;
}
