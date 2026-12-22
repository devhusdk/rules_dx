#include <cuda_runtime_api.h>
#include <driver_types.h>

#include "cuda/tests/fixtures/cuda_app/kernels/common.cuh"
#include "cuda/tests/fixtures/cuda_app/kernels/kernels.h"

namespace {

__global__ void __launch_bounds__(kDxBlock)
    dx_vector_add_kernel(int n, const int *lhs, const int *rhs, int *out) {
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (index < n) {
    out[index] = dx_add(lhs[index], rhs[index]);
  }
}

} // namespace

extern "C" int dx_kernels_device_count(void) {
  int count = 0;
  if (cudaGetDeviceCount(&count) != cudaSuccess) {
    return 0;
  }
  return count;
}

extern "C" int dx_vector_add_gpu(int n, const int *lhs, const int *rhs,
                                 int *out) {
  int *device_lhs = nullptr;
  int *device_rhs = nullptr;
  int *device_out = nullptr;
  int status = 1;
  if (dx_device_copy(n, lhs, &device_lhs) &&
      dx_device_copy(n, rhs, &device_rhs) &&
      dx_device_copy(n, nullptr, &device_out)) {
    dx_vector_add_kernel<<<dx_grid(n), kDxBlock, 0, nullptr>>>(
        n, device_lhs, device_rhs, device_out);
    if (cudaGetLastError() == cudaSuccess &&
        cudaDeviceSynchronize() == cudaSuccess &&
        cudaMemcpy(out, device_out, dx_bytes(n), cudaMemcpyDeviceToHost) ==
            cudaSuccess) {
      status = 0;
    }
  }
  const bool freed_lhs = dx_device_free(device_lhs);
  const bool freed_rhs = dx_device_free(device_rhs);
  const bool freed_out = dx_device_free(device_out);
  return freed_lhs && freed_rhs && freed_out ? status : 1;
}

extern "C" void dx_vector_add_cpu(int n, const int *lhs, const int *rhs,
                                  int *out) {
  for (int i = 0; i < n; ++i) {
    out[i] = dx_add(lhs[i], rhs[i]);
  }
}
