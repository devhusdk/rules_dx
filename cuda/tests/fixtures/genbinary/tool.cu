#include <cstdio>

#include "cuda/tests/fixtures/genbinary/greeting.cuh"

int main() {
  std::puts(genbinary_greeting());
  return 0;
}
