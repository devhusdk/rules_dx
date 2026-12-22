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
  int *device_input = nullptr;
  int *device_out = nullptr;
  int status = 1;
  if (dx_device_copy(n, input, &device_input) &&
      dx_device_copy(n, nullptr, &device_out)) {
    dx_stencil_kernel<<<dx_grid(n), kDxBlock, 0, nullptr>>>(n, device_input,
                                                            device_out);
    if (cudaGetLastError() == cudaSuccess &&
        cudaDeviceSynchronize() == cudaSuccess &&
        cudaMemcpy(out, device_out, dx_bytes(n), cudaMemcpyDeviceToHost) ==
            cudaSuccess) {
      status = 0;
    }
  }
  const bool freed_input = dx_device_free(device_input);
  const bool freed_out = dx_device_free(device_out);
  return freed_input && freed_out ? status : 1;
}

extern "C" void dx_stencil_cpu(int n, const int *input, int *out) {
  for (int i = 0; i < n; ++i) {
    out[i] = dx_stencil_at(n, input, i);
  }
}
