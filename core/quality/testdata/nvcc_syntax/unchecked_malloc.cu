#include <cuda_runtime_api.h>

__host__ void unchecked_malloc(void **out) { cudaMalloc(out, 1); }
