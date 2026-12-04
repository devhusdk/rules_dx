#include <cstdio>

#include "cuda/tests/fixtures/executable/add.h"

namespace {
constexpr int kNeverArgc = 100;
}

int main(int argc, char ** /*argv*/) {
  if (argc > kNeverArgc) {
    dx_exec_add_launch(0, nullptr, nullptr);
  }
  std::puts("executable ok");
  return 0;
}
