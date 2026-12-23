#include <cstddef>
#include <cstdint>
#include <utility>
#include <vector>

#include "cuda/tests/fixtures/cublas/cublas_saxpy.h"
#include "dx/gpu_check.h"

namespace {

constexpr double kAbsTol = 1e-5;
constexpr double kRelTol = 1e-6;
constexpr uint32_t kMultiplier = 1664525U;
constexpr uint32_t kIncrement = 1013904223U;
constexpr uint32_t kDropBits = 8;
constexpr float kDraws = 16777216.0F;
constexpr float kSpan = 4.0F;

struct Case {
  const char *name;
  int count;
  float alpha;
  uint32_t seed;
};

constexpr Case kWhole = {"cublas_saxpy_1m", 1048576, 2.5F, 1856U};
constexpr Case kTail = {"cublas_saxpy_tail", 100003, -0.75F, 3335U};

float Uniform(uint32_t *state) {
  *state = (*state * kMultiplier) + kIncrement;
  return (static_cast<float>(*state >> kDropBits) / kDraws * kSpan) -
         (kSpan / 2);
}

void Cublas(const Case &input) {
  uint32_t state = input.seed;
  std::vector<float> x_values(static_cast<size_t>(input.count));
  std::vector<float> y_values(x_values.size());
  for (size_t i = 0; i < x_values.size(); ++i) {
    x_values.at(i) = Uniform(&state);
    y_values.at(i) = Uniform(&state);
  }
  std::vector<float> want = y_values;
  std::vector<float> got = y_values;
  if (dx_cublas_kernel_gpu(input.count, x_values.data(), want.data(),
                           input.alpha) != 0) {
    want = std::move(y_values);
    dx_cublas_saxpy_cpu(input.count, x_values.data(), want.data(), input.alpha);
  }
  const bool computed = dx_cublas_saxpy_gpu(input.count, x_values.data(),
                                            got.data(), input.alpha) == 0;
  dx_gpu_check(input.name, want.data(), computed ? got.data() : nullptr,
               input.count, kAbsTol, kRelTol);
}

} // namespace

extern "C" int dx_gpu_test_main(void) {
  Cublas(kWhole);
  Cublas(kTail);
  return 0;
}
