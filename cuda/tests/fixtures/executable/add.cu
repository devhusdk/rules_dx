#include "cuda/tests/fixtures/executable/add.h"

namespace {

constexpr int kBlock = 256;

__global__ void __launch_bounds__(kBlock)
    dx_exec_add_kernel(int n, const int *x, int *y) {
  const int i = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (i < n) {
    y[i] += x[i];
  }
}

} // namespace

extern "C" int dx_exec_add_launch(int n, const int *x, int *y) {
  dx_exec_add_kernel<<<static_cast<unsigned int>((n + kBlock - 1) / kBlock),
                       kBlock, 0, nullptr>>>(n, x, y);
  return 0;
}
