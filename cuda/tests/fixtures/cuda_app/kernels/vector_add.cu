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
  int *device_lhs = dx_device_copy(n, lhs);
  int *device_rhs = dx_device_copy(n, rhs);
  int *device_out = dx_device_copy(n, nullptr);
  int status = 1;
  if (device_lhs != nullptr && device_rhs != nullptr && device_out != nullptr) {
    dx_vector_add_kernel<<<dx_grid(n), kDxBlock, 0, nullptr>>>(
        n, device_lhs, device_rhs, device_out);
    if (cudaGetLastError() == cudaSuccess &&
        cudaDeviceSynchronize() == cudaSuccess &&
        cudaMemcpy(out, device_out, dx_bytes(n), cudaMemcpyDeviceToHost) ==
            cudaSuccess) {
      status = 0;
    }
  }
  cudaFree(device_lhs);
  cudaFree(device_rhs);
  cudaFree(device_out);
  return status;
}

extern "C" void dx_vector_add_cpu(int n, const int *lhs, const int *rhs,
                                  int *out) {
  for (int i = 0; i < n; ++i) {
    out[i] = dx_add(lhs[i], rhs[i]);
  }
}
