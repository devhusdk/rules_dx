#ifndef DX_CUDA_TESTING_GPU_FACTS_H_
#define DX_CUDA_TESTING_GPU_FACTS_H_

#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace dx_gpu {

enum class Status : std::uint8_t { kPass, kFail, kUnavailable, kUnsupported };

const char *StatusName(Status status);

struct Declared {
  std::string min_compute_capability;
  std::string min_driver;
  std::string runtime;
  std::string device_compute_capability;
  std::string device_driver;
};

struct Check {
  std::string name;
  int n = 0;
  double max_abs_error = 0.0;
  double abs_tol = 0.0;
  double rel_tol = 0.0;
  bool ok = false;
};

struct Probe {
  std::string error;
  int device_count = 0;
  int driver = 0;
  int runtime = 0;
  std::string device_name;
  int cc_major = 0;
  int cc_minor = 0;
  unsigned long long memory_bytes = 0;
  bool ran = false;
  int main_result = 0;
  std::vector<Check> checks;
};

struct Verdict {
  Status status = Status::kFail;
  std::string reason;
};

std::string_view DeclaredError(const Declared &declared);

Verdict CheckDevice(const Probe &probe, const Declared &declared);

Verdict Classify(const Probe &probe, const Declared &declared);

struct Samples {
  const float *want = nullptr;
  const float *got = nullptr;
  int n = 0;
};

struct Tolerance {
  double abs = 0.0;
  double rel = 0.0;
};

Check Compare(const char *name, const Samples &samples,
              const Tolerance &tolerance);

std::string CudaVersion(int encoded);

struct CudaError {
  const char *name = nullptr;
  int status = 0;
};

std::string CallError(const char *call, const CudaError &error);

int LinkedRuntime(bool read_ok, int reported, int linked);

std::string FactsJson(const Probe &probe, const Declared &declared,
                      const Verdict &verdict);

} // namespace dx_gpu

#endif
