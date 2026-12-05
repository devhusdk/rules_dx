#include <cstdio>

int dx_defines_value();

namespace {
constexpr int kExpectedValue = 1024;
}

int main() {
  if (dx_defines_value() != kExpectedValue) {
    return 1;
  }
  std::puts("defines ok");
  return 0;
}
