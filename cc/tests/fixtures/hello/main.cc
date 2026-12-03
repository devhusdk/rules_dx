// Seed C++ binary; consumer of cc_binary.
#include <iostream>

#include "cc/tests/fixtures/hello/hello.h"

namespace {

constexpr int kAnswerBase = 40;

} // namespace

int main() {
  std::cout << "hello " << Add(kAnswerBase, 2) << "\n";
  return 0;
}
