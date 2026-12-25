#include <cstddef>
#include <vector>

#include "cuda/tests/fixtures/cuda_app/kernels/kernels.h"
#include "dx/gpu_check.h"

namespace {

constexpr size_t kLeftPeriod = 97;
constexpr size_t kRightStep = 7;
constexpr size_t kRightPeriod = 89;

std::vector<float> ToFloat(const std::vector<int> &values) {
  return std::vector<float>(values.begin(), values.end());
}

} // namespace

extern "C" int dx_gpu_test_main(void) {
  const int n = 4096;
  std::vector<int> a(n);
  std::vector<int> b(n);
  for (size_t i = 0; i < a.size(); ++i) {
    a.at(i) = static_cast<int>(i % kLeftPeriod);
    b.at(i) = static_cast<int>((i * kRightStep) % kRightPeriod);
  }

  std::vector<int> want_add(n);
  std::vector<int> got_add(n);
  dx_vector_add_cpu(n, a.data(), b.data(), want_add.data());
  std::vector<float> want = ToFloat(want_add);
  if (dx_vector_add_gpu(n, a.data(), b.data(), got_add.data()) != 0) {
    dx_gpu_check("vector_add", want.data(), nullptr, n, 0.0, 0.0);
  } else {
    std::vector<float> got = ToFloat(got_add);
    dx_gpu_check("vector_add", want.data(), got.data(), n, 0.0, 0.0);
  }

  std::vector<int> want_stencil(n);
  std::vector<int> got_stencil(n);
  dx_stencil_cpu(n, want_add.data(), want_stencil.data());
  want = ToFloat(want_stencil);
  if (dx_stencil_gpu(n, want_add.data(), got_stencil.data()) != 0) {
    dx_gpu_check("stencil", want.data(), nullptr, n, 0.0, 0.0);
  } else {
    std::vector<float> got = ToFloat(got_stencil);
    dx_gpu_check("stencil", want.data(), got.data(), n, 0.0, 0.0);
  }

  const float want_sum = static_cast<float>(dx_reduce_sum_cpu(n, a.data()));
  long long sum = 0;
  if (dx_reduce_sum_gpu(n, a.data(), &sum) != 0) {
    dx_gpu_check("reduce_sum", &want_sum, nullptr, 1, 0.0, 0.0);
  } else {
    const float got_sum = static_cast<float>(sum);
    dx_gpu_check("reduce_sum", &want_sum, &got_sum, 1, 0.0, 0.0);
  }
  return 0;
}
