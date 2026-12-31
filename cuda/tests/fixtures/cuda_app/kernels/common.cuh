#ifndef DX_CUDA_APP_COMMON_CUH_
#define DX_CUDA_APP_COMMON_CUH_

#include <cuda_runtime.h>

#include <cstddef>

constexpr int kDxBlock = 256;

inline unsigned int dx_grid(int n) {
  return static_cast<unsigned int>((n + kDxBlock - 1) / kDxBlock);
}

inline size_t dx_bytes(int n) { return static_cast<size_t>(n) * sizeof(int); }

__host__ __device__ inline int dx_add(int a, int b) { return a + b; }

__host__ __device__ inline int dx_stencil_at(int n, const int *in, int i) {
  const int left = i > 0 ? in[i - 1] : 0;
  const int right = i + 1 < n ? in[i + 1] : 0;
  return left + in[i] + right;
}

// Allocates `*device` and fills it from `host` unless that is null. Free
// `*device` with dx_device_free, also after a failure.
inline bool dx_device_copy(int n, const int *host, int **device) {
  return cudaMalloc(device, dx_bytes(n)) == cudaSuccess &&
         (host == nullptr || cudaMemcpy(*device, host, dx_bytes(n),
                                        cudaMemcpyHostToDevice) == cudaSuccess);
}

inline bool dx_device_free(void *device) {
  return cudaFree(device) == cudaSuccess;
}

#endif
