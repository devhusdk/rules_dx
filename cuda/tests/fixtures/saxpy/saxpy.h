#ifndef DX_CUDA_SAXPY_H_
#define DX_CUDA_SAXPY_H_

#ifdef __cplusplus
extern "C" {
#endif

int dx_saxpy_device_count(void);
int dx_saxpy_gpu(int n, const float *x_values, float *y_values, float alpha);
void dx_saxpy_cpu(int n, const float *x_values, float *y_values, float alpha);

#ifdef __cplusplus
}
#endif

#endif
