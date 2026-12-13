#include <cstddef>
#include <cstdio>
#include <exception>
#include <iostream>
#include <vector>

#include "cuda/tests/fixtures/cuda_app/kernels/kernels.h"

namespace {

constexpr int kCount = 4096;
constexpr size_t kCountSize = static_cast<size_t>(kCount);

struct Result {
  long long add = 0;
  long long stencil = 0;
};

bool run_gpu(const std::vector<int> &lhs, const std::vector<int> &rhs,
             Result *result) {
  std::vector<int> sums(kCountSize);
  std::vector<int> smoothed(kCountSize);
  return dx_kernels_device_count() > 0 &&
         dx_vector_add_gpu(kCount, lhs.data(), rhs.data(), sums.data()) == 0 &&
         dx_stencil_gpu(kCount, sums.data(), smoothed.data()) == 0 &&
         dx_reduce_sum_gpu(kCount, sums.data(), &result->add) == 0 &&
         dx_reduce_sum_gpu(kCount, smoothed.data(), &result->stencil) == 0;
}

Result run_cpu(const std::vector<int> &lhs, const std::vector<int> &rhs) {
  std::vector<int> sums(kCountSize);
  std::vector<int> smoothed(kCountSize);
  dx_vector_add_cpu(kCount, lhs.data(), rhs.data(), sums.data());
  dx_stencil_cpu(kCount, sums.data(), smoothed.data());
  Result result;
  result.add = dx_reduce_sum_cpu(kCount, sums.data());
  result.stencil = dx_reduce_sum_cpu(kCount, smoothed.data());
  return result;
}

} // namespace

int main() {
  try {
    std::vector<int> lhs(kCountSize);
    std::vector<int> rhs(kCountSize);
    for (size_t i = 0; i < kCountSize; ++i) {
      lhs.at(i) = static_cast<int>(i);
      rhs.at(i) = 2 * static_cast<int>(i);
    }
    Result result;
    if (!run_gpu(lhs, rhs, &result)) {
      result = run_cpu(lhs, rhs);
    }
    std::cout << "cuda-app n=" << kCount << " add=" << result.add
              << " stencil=" << result.stencil << '\n';
    return 0;
  } catch (const std::exception &error) {
    (void)std::fputs(error.what(), stderr);
    (void)std::fputc('\n', stderr);
    return 1;
  }
}
