#include "cuda/tests/fixtures/rdc/scale.cuh"

__device__ float dx_rdc_scale(float alpha, float value) {
  return alpha * value;
}
