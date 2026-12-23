#include "cuda/tests/fixtures/executable/add.h"

__global__ void __launch_bounds__(256) dx_exec_add_kernel(int n, const int *x, int *y) {
  int i = blockIdx.x * blockDim.x + threadIdx.x;
  if (i < n) {
    y[i] += x[i];
  }
}

extern "C" int dx_exec_add_launch(int n, const int *x, int *y) {
  dx_exec_add_kernel<<<static_cast<unsigned int>((n + 255) / 256), 256, 0, 0>>>(
      n, x, y);
  return 0;
}
