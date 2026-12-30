#include <cuda_runtime.h>
#include <cuda_runtime_api.h>
#include <driver_types.h>
#include <nvbench/benchmark_base.cuh>
#include <nvbench/create.cuh>
#include <nvbench/launch.cuh>
#include <nvbench/main.cuh>
#include <nvbench/state.cuh>

#include <cstddef>

namespace {

constexpr int kBlock = 256;
constexpr int kElements = 65536;
constexpr float kAlpha = 2.0F;

__global__ void __launch_bounds__(kBlock)
    saxpy_kernel(float alpha, const float *x_values, float *y_values, int n) {
  const int index = static_cast<int>((blockIdx.x * blockDim.x) + threadIdx.x);
  if (index < n) {
    y_values[index] = (alpha * x_values[index]) + y_values[index];
  }
}

void saxpy_bench(nvbench::state &state) {
  const auto n = static_cast<int>(state.get_int64("n"));
  const size_t bytes = static_cast<size_t>(n) * sizeof(float);
  float *x_values = nullptr;
  float *y_values = nullptr;
  if (cudaMalloc(&x_values, bytes) != cudaSuccess ||
      cudaMalloc(&y_values, bytes) != cudaSuccess) {
    state.skip("cudaMalloc failed");
  } else {
    state.exec([=](nvbench::launch &launch) {
      saxpy_kernel<<<static_cast<unsigned int>((n + kBlock - 1) / kBlock),
                     kBlock, 0, launch.get_stream()>>>(kAlpha, x_values,
                                                       y_values, n);
    });
  }
  if (cudaFree(x_values) != cudaSuccess || cudaFree(y_values) != cudaSuccess) {
    state.skip("cudaFree failed");
  }
}

NVBENCH_BENCH(saxpy_bench).add_int64_axis("n", {kElements});

} // namespace

NVBENCH_MAIN
