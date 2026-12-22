#include <cstddef>
#include <vector>

#include "cuda/tests/fixtures/rdc/axpy.h"
#include "dx/gpu_check.h"

namespace {

const double kAbsTol = 1e-5;
const double kRelTol = 1e-6;

bool Axpy(const char* name, int n, float a) {
  std::vector<float> x(static_cast<size_t>(n));
  std::vector<float> y(x.size());
  for (size_t i = 0; i < x.size(); ++i) {
    x[i] = static_cast<float>(i % 17) - 8.0f;
    y[i] = static_cast<float>(i % 5);
  }
  std::vector<float> want = y;
  std::vector<float> got = y;
  dx_rdc_axpy_cpu(n, x.data(), want.data(), a);
  if (dx_rdc_axpy_gpu(n, x.data(), got.data(), a) != 0) {
    return dx_gpu_check(name, want.data(), nullptr, n, kAbsTol, kRelTol);
  }
  return dx_gpu_check(name, want.data(), got.data(), n, kAbsTol, kRelTol);
}

}

extern "C" int dx_gpu_test_main(void) {
  Axpy("rdc_axpy_1m", 1 << 20, 2.5f);
  Axpy("rdc_axpy_tail", 100003, -0.75f);
  return 0;
}
