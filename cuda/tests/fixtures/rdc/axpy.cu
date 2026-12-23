#include <cuda_runtime.h>
#include <cuda_runtime_api.h>
#include <driver_types.h>

#include <cstddef>

#include "cuda/tests/fixtures/rdc/axpy.h"
#include "cuda/tests/fixtures/rdc/scale.cuh"

namespace {

constexpr int kBlock = 256;

__global__ void __launch_bounds__(kBlock)
    dx_rdc_axpy_kernel(int n, const float *x_values, float *y_values,
                       float alpha) {
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (index < n) {
    y_values[index] = dx_rdc_scale(alpha, x_values[index]) + y_values[index];
  }
}

} // namespace

extern "C" int dx_rdc_device_count(void) {
  int count = 0;
  if (cudaGetDeviceCount(&count) != cudaSuccess) {
    return 0;
  }
  return count;
}

extern "C" int dx_rdc_axpy_gpu(int n, const float *x_values, float *y_values,
                               float alpha) {
  const size_t bytes = static_cast<size_t>(n) * sizeof(float);
  float *device_x = nullptr;
  float *device_y = nullptr;
  const bool copied = cudaMalloc(&device_x, bytes) == cudaSuccess &&
                      cudaMalloc(&device_y, bytes) == cudaSuccess &&
                      cudaMemcpy(device_x, x_values, bytes,
                                 cudaMemcpyHostToDevice) == cudaSuccess &&
                      cudaMemcpy(device_y, y_values, bytes,
                                 cudaMemcpyHostToDevice) == cudaSuccess;
  if (copied) {
    dx_rdc_axpy_kernel<<<static_cast<unsigned int>((n + kBlock - 1) / kBlock),
                         kBlock, 0, nullptr>>>(n, device_x, device_y, alpha);
  }
  const bool computed = copied && cudaDeviceSynchronize() == cudaSuccess &&
                        cudaMemcpy(y_values, device_y, bytes,
                                   cudaMemcpyDeviceToHost) == cudaSuccess;
  const bool freed_x = cudaFree(device_x) == cudaSuccess;
  const bool freed_y = cudaFree(device_y) == cudaSuccess;
  return computed && freed_x && freed_y ? 0 : 1;
}

extern "C" void dx_rdc_axpy_cpu(int n, const float *x_values, float *y_values,
                                float alpha) {
  for (int i = 0; i < n; ++i) {
    y_values[i] = (alpha * x_values[i]) + y_values[i];
  }
}
