#ifndef DX_CUDA_APP_KERNELS_H_
#define DX_CUDA_APP_KERNELS_H_

#ifdef __cplusplus
extern "C" {
#endif

int dx_kernels_device_count(void);
int dx_vector_add_gpu(int n, const int *lhs, const int *rhs, int *out);
void dx_vector_add_cpu(int n, const int *lhs, const int *rhs, int *out);
int dx_reduce_sum_gpu(int n, const int *values, long long *sum);
long long dx_reduce_sum_cpu(int n, const int *values);
int dx_stencil_gpu(int n, const int *input, int *out);
void dx_stencil_cpu(int n, const int *input, int *out);

#ifdef __cplusplus
}
#endif

#endif
