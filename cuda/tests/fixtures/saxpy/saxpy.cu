#include <cuda_runtime.h>
#include <cuda_runtime_api.h>
#include <driver_types.h>

#include <cstddef>

#include "cuda/tests/fixtures/saxpy/saxpy.cuh"
#include "cuda/tests/fixtures/saxpy/saxpy.h"

namespace {

constexpr int kBlock = 256;

__global__ void __launch_bounds__(kBlock)
    dx_saxpy_kernel(int n, const float *x_values, float *y_values,
                    float alpha) {
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (index < n) {
    y_values[index] = dx_saxpy_one(alpha, x_values[index], y_values[index]);
  }
}

} // namespace

extern "C" int dx_saxpy_device_count(void) {
  int count = 0;
  if (cudaGetDeviceCount(&count) != cudaSuccess) {
    return 0;
  }
  return count;
}

extern "C" int dx_saxpy_gpu(int n, const float *x_values, float *y_values,
                            float alpha) {
  const size_t bytes = static_cast<size_t>(n) * sizeof(float);
  float *device_x = nullptr;
  float *device_y = nullptr;
  if (cudaMalloc(&device_x, bytes) != cudaSuccess) {
    return 1;
  }
  if (cudaMalloc(&device_y, bytes) != cudaSuccess) {
    cudaFree(device_x);
    return 1;
  }
  cudaMemcpy(device_x, x_values, bytes, cudaMemcpyHostToDevice);
  cudaMemcpy(device_y, y_values, bytes, cudaMemcpyHostToDevice);
  dx_saxpy_kernel<<<(n + kBlock - 1) / kBlock, kBlock, 0, 0>>>(n, device_x,
                                                               device_y, alpha);
  const cudaError_t status = cudaDeviceSynchronize();
  cudaMemcpy(y_values, device_y, bytes, cudaMemcpyDeviceToHost);
  cudaFree(device_x);
  cudaFree(device_y);
  return status == cudaSuccess ? 0 : 1;
}

extern "C" void dx_saxpy_cpu(int n, const float *x_values, float *y_values,
                             float alpha) {
  for (int i = 0; i < n; ++i) {
    y_values[i] = dx_saxpy_one(alpha, x_values[i], y_values[i]);
  }
}
