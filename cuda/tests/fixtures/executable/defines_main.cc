#include <cstdio>

#include "cuda/tests/fixtures/executable/defines.h"

int main() {
  if (dx_defines_value() != kExpectedValue) {
    return 1;
  }
  std::puts("defines ok");
  return 0;
}
