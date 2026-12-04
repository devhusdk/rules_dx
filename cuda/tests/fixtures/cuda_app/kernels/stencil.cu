#include <cuda_runtime_api.h>
#include <driver_types.h>

#include "cuda/tests/fixtures/cuda_app/kernels/common.cuh"
#include "cuda/tests/fixtures/cuda_app/kernels/kernels.h"

namespace {

__global__ void __launch_bounds__(kDxBlock)
    dx_stencil_kernel(int n, const int *input, int *out) {
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (index < n) {
    out[index] = dx_stencil_at(n, input, index);
  }
}

} // namespace

extern "C" int dx_stencil_gpu(int n, const int *input, int *out) {
  int *device_input = dx_device_copy(n, input);
  int *device_out = dx_device_copy(n, nullptr);
  int status = 1;
  if (device_input != nullptr && device_out != nullptr) {
    dx_stencil_kernel<<<dx_grid(n), kDxBlock, 0, nullptr>>>(n, device_input,
                                                            device_out);
    if (cudaGetLastError() == cudaSuccess &&
        cudaDeviceSynchronize() == cudaSuccess &&
        cudaMemcpy(out, device_out, dx_bytes(n), cudaMemcpyDeviceToHost) ==
            cudaSuccess) {
      status = 0;
    }
  }
  cudaFree(device_input);
  cudaFree(device_out);
  return status;
}

extern "C" void dx_stencil_cpu(int n, const int *input, int *out) {
  for (int i = 0; i < n; ++i) {
    out[i] = dx_stencil_at(n, input, i);
  }
}
