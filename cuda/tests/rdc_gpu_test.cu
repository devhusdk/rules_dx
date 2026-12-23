#include <cstddef>
#include <utility>
#include <vector>

#include "cuda/tests/fixtures/rdc/axpy.h"
#include "dx/gpu_check.h"

namespace {

constexpr double kAbsTol = 1e-5;
constexpr double kRelTol = 1e-6;
constexpr size_t kXPeriod = 17;
constexpr size_t kYPeriod = 5;
constexpr float kXShift = 8.0F;

struct Case {
  const char *name;
  int count;
  float alpha;
};

constexpr Case kWhole = {"rdc_axpy_1m", 1048576, 2.5F};
constexpr Case kTail = {"rdc_axpy_tail", 100003, -0.75F};

void Axpy(const Case &input) {
  std::vector<float> x_values(static_cast<size_t>(input.count));
  std::vector<float> y_values(x_values.size());
  for (size_t i = 0; i < x_values.size(); ++i) {
    x_values.at(i) = static_cast<float>(i % kXPeriod) - kXShift;
    y_values.at(i) = static_cast<float>(i % kYPeriod);
  }
  std::vector<float> want = y_values;
  std::vector<float> got = std::move(y_values);
  dx_rdc_axpy_cpu(input.count, x_values.data(), want.data(), input.alpha);
  const bool computed = dx_rdc_axpy_gpu(input.count, x_values.data(),
                                        got.data(), input.alpha) == 0;
  dx_gpu_check(input.name, want.data(), computed ? got.data() : nullptr,
               input.count, kAbsTol, kRelTol);
}

} // namespace

extern "C" int dx_gpu_test_main(void) {
  Axpy(kWhole);
  Axpy(kTail);
  return 0;
}
