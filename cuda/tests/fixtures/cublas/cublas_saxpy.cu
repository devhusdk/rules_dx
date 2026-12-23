#include <cublas_api.h>
#include <cublas_v2.h>
#include <cuda_runtime.h>
#include <cuda_runtime_api.h>
#include <driver_types.h>

#include <cstddef>

#include "cuda/tests/fixtures/cublas/cublas_saxpy.h"

namespace {

constexpr int kBlock = 256;

__global__ void __launch_bounds__(kBlock)
    dx_cublas_kernel(int n, const float *x_values, float *y_values,
                     float alpha) {
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (index < n) {
    y_values[index] = (alpha * x_values[index]) + y_values[index];
  }
}

// Copies x and y to the device, runs `compute` on them and copies y back.
// `compute` returns whether it succeeded.
template <typename Compute>
int RunOnDevice(int n, const float *x_values, float *y_values,
                Compute compute) {
  const size_t bytes = static_cast<size_t>(n) * sizeof(float);
  float *device_x = nullptr;
  float *device_y = nullptr;
  const bool copied = cudaMalloc(&device_x, bytes) == cudaSuccess &&
                      cudaMalloc(&device_y, bytes) == cudaSuccess &&
                      cudaMemcpy(device_x, x_values, bytes,
                                 cudaMemcpyHostToDevice) == cudaSuccess &&
                      cudaMemcpy(device_y, y_values, bytes,
                                 cudaMemcpyHostToDevice) == cudaSuccess;
  const bool computed = copied && compute(device_x, device_y) &&
                        cudaDeviceSynchronize() == cudaSuccess &&
                        cudaMemcpy(y_values, device_y, bytes,
                                   cudaMemcpyDeviceToHost) == cudaSuccess;
  const bool freed_x = cudaFree(device_x) == cudaSuccess;
  const bool freed_y = cudaFree(device_y) == cudaSuccess;
  return computed && freed_x && freed_y ? 0 : 1;
}

} // namespace

extern "C" int dx_cublas_device_count(void) {
  int count = 0;
  if (cudaGetDeviceCount(&count) != cudaSuccess) {
    return 0;
  }
  return count;
}

extern "C" int dx_cublas_saxpy_gpu(int n, const float *x_values,
                                   float *y_values, float alpha) {
  return RunOnDevice(
      n, x_values, y_values, [&](float *device_x, float *device_y) {
        cublasHandle_t handle = nullptr;
        if (cublasCreate(&handle) != CUBLAS_STATUS_SUCCESS) {
          return false;
        }
        const bool computed = cublasSaxpy(handle, n, &alpha, device_x, 1,
                                          device_y, 1) == CUBLAS_STATUS_SUCCESS;
        const bool destroyed = cublasDestroy(handle) == CUBLAS_STATUS_SUCCESS;
        return computed && destroyed;
      });
}

extern "C" int dx_cublas_kernel_gpu(int n, const float *x_values,
                                    float *y_values, float alpha) {
  return RunOnDevice(
      n, x_values, y_values, [&](float *device_x, float *device_y) {
        dx_cublas_kernel<<<static_cast<unsigned int>((n + kBlock - 1) / kBlock),
                           kBlock, 0, nullptr>>>(n, device_x, device_y, alpha);
        return true;
      });
}

extern "C" void dx_cublas_saxpy_cpu(int n, const float *x_values,
                                    float *y_values, float alpha) {
  for (int i = 0; i < n; ++i) {
    y_values[i] = (alpha * x_values[i]) + y_values[i];
  }
}
