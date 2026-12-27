#include "cuda/tests/fixtures/checks/fill.h"
#include "dx/gpu_check.h"

extern "C" int dx_gpu_test_main(void) {
  const float want = 1;
  const auto got = static_cast<float>(Fill(1));
  dx_gpu_check("fill", &want, &got, 1, 0, 0);
  return 0;
}
