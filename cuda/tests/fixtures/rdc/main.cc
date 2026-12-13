#include <cstddef>
#include <cstdio>
#include <exception>
#include <iostream>
#include <vector>

#include "cuda/tests/fixtures/rdc/axpy.h"

namespace {
constexpr int kCount = 1024;
constexpr size_t kCountSize = static_cast<size_t>(kCount);
constexpr float kAlpha = 2.0F;
constexpr float kInitialY = 1.0F;
} // namespace

int main() {
  try {
    std::vector<float> x_values(kCountSize);
    std::vector<float> y_values(kCountSize, kInitialY);
    for (size_t i = 0; i < kCountSize; ++i) {
      x_values.at(i) = static_cast<float>(i);
    }
    if (dx_rdc_device_count() == 0 ||
        dx_rdc_axpy_gpu(kCount, x_values.data(), y_values.data(), kAlpha) !=
            0) {
      y_values.assign(kCountSize, kInitialY);
      dx_rdc_axpy_cpu(kCount, x_values.data(), y_values.data(), kAlpha);
    }
    long long sum = 0;
    for (const float value : y_values) {
      sum += static_cast<long long>(value);
    }
    std::cout << "rdc n=" << kCount << " sum=" << sum << '\n';
    return 0;
  } catch (const std::exception &error) {
    (void)std::fputs(error.what(), stderr);
    (void)std::fputc('\n', stderr);
    return 1;
  }
}
