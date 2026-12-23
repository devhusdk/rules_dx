#include <cuda/std/array>

#include <cuda_runtime.h>
#include <cuda_runtime_api.h>
#include <device_atomic_functions.h>
#include <driver_types.h>

#include "cuda/tests/fixtures/cuda_app/kernels/common.cuh"
#include "cuda/tests/fixtures/cuda_app/kernels/kernels.h"

namespace {

__global__ void __launch_bounds__(kDxBlock)
    dx_reduce_kernel(int n, const int *values, unsigned long long *sum) {
  __shared__ cuda::std::array<long long, kDxBlock> shared;
  long long *partial = shared.data();
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  const int lane = static_cast<int>(threadIdx.x);
  partial[lane] = index < n ? values[index] : 0;
  __syncthreads();
  for (int stride = static_cast<int>(blockDim.x) / 2; stride > 0; stride /= 2) {
    if (lane < stride) {
      partial[lane] += partial[lane + stride];
    }
    __syncthreads();
  }
  if (lane == 0) {
    atomicAdd(sum, static_cast<unsigned long long>(partial[0]));
  }
}

} // namespace

extern "C" int dx_reduce_sum_gpu(int n, const int *values, long long *sum) {
  int *device_values = nullptr;
  unsigned long long *device_sum = nullptr;
  int status = 1;
  if (dx_device_copy(n, values, &device_values) &&
      cudaMalloc(&device_sum, sizeof(*device_sum)) == cudaSuccess &&
      cudaMemset(device_sum, 0, sizeof(*device_sum)) == cudaSuccess) {
    dx_reduce_kernel<<<dx_grid(n), kDxBlock, 0, nullptr>>>(n, device_values,
                                                           device_sum);
    unsigned long long host = 0;
    if (cudaGetLastError() == cudaSuccess &&
        cudaDeviceSynchronize() == cudaSuccess &&
        cudaMemcpy(&host, device_sum, sizeof(host), cudaMemcpyDeviceToHost) ==
            cudaSuccess) {
      *sum = static_cast<long long>(host);
      status = 0;
    }
  }
  const bool freed_values = dx_device_free(device_values);
  const bool freed_sum = dx_device_free(device_sum);
  return freed_values && freed_sum ? status : 1;
}

extern "C" long long dx_reduce_sum_cpu(int n, const int *values) {
  long long sum = 0;
  for (int i = 0; i < n; ++i) {
    sum += values[i];
  }
  return sum;
}
