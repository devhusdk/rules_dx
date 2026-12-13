#include <array>
#include <cstdio>
#include <exception>
#include <iostream>

#include "cuda/tests/fixtures/executable/add.h"
#include "cuda/tests/fixtures/rdc/axpy.h"

namespace {
constexpr int kNeverArgc = 100;
constexpr int kLength = 4;
constexpr float kScale = 2.0F;
constexpr int kExpectedLast = 9;
} // namespace

int main(int argc, char ** /*argv*/) {
  try {
    const std::array<float, kLength> input = {1, 2, 3, 4};
    std::array<float, kLength> output = {1, 1, 1, 1};
    dx_rdc_axpy_cpu(kLength, input.data(), output.data(), kScale);
    if (argc > kNeverArgc) {
      dx_exec_add_launch(0, nullptr, nullptr);
    }
    std::cout << "rdc executable sum="
              << static_cast<int>(output.at(0) + output.at(1) + output.at(2) +
                                  output.at(3))
              << '\n';
    return static_cast<int>(output.at(kLength - 1)) == kExpectedLast ? 0 : 1;
  } catch (const std::exception &error) {
    (void)std::fputs(error.what(), stderr);
    (void)std::fputc('\n', stderr);
    return 1;
  }
}
