#ifndef CORE_QUALITY_TESTDATA_NVCC_SYNTAX_CLEAN_CUH_
#define CORE_QUALITY_TESTDATA_NVCC_SYNTAX_CLEAN_CUH_
__global__ void __launch_bounds__(1) clean_kernel(int *out);

template <typename T>
__global__ void __launch_bounds__(1) clean_template_kernel(T *out) {
  *out = T{};
}
#endif
