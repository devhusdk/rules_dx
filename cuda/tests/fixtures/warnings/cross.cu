int host_only() { return 1; }
__host__ __device__ int both() { return host_only(); }
__device__ int use() { return both(); }
