#pragma nv_diagnostic push
#pragma nv_diag_suppress 177 // the plugin needs it
__global__ void __launch_bounds__(1) hushed_kernel(int *out) {
  int hushed_value = 0;
  *out = 1;
}
#pragma nv_diagnostic pop

__global__ void __launch_bounds__(1) reported_kernel(int *out) {
  int reported_value = 0;
  *out = 1;
}
