#include <cuda_runtime_api.h>
#include <driver_types.h>

#include <cstdint>
#include <cstdlib>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <iterator>
#include <sstream>
#include <string>
#include <vector>

#include "cuda/private/gpu/gpu_device.h"
#include "cuda/private/gpu/gpu_facts.h"
#include "cuda/private/gpu/gpu_guard.h"
#include "dx/gpu_check.h"

namespace {

std::vector<dx_gpu::Check> &Checks() {
  static std::vector<dx_gpu::Check> checks;
  return checks;
}

std::string Env(const char *name) {
  const char *value = std::getenv(name);
  return value != nullptr ? value : "";
}

bool Failed(cudaError_t status, const char *call, dx_gpu::Probe *probe) {
  if (status == cudaSuccess) {
    return false;
  }
  probe->error = dx_gpu::CallError(
      call, {cudaGetErrorName(status), static_cast<int>(status)});
  return true;
}

constexpr int kFaultCodeDigits = 8;

enum class ProbeCall : std::uint8_t {
  kProbeStart,
  kRuntimeGetVersion,
  kDriverGetVersion,
  kGetDeviceCount,
};

const char *CallName(ProbeCall call) {
  switch (call) {
  case ProbeCall::kRuntimeGetVersion:
    return "cudaRuntimeGetVersion";
  case ProbeCall::kDriverGetVersion:
    return "cudaDriverGetVersion";
  case ProbeCall::kGetDeviceCount:
    return "cudaGetDeviceCount";
  case ProbeCall::kProbeStart:
    break;
  }
  return "gpu probe";
}

// Crosses the probe pipe, so it holds only plain integers.
struct Versions {
  ProbeCall call;
  int status;
  int runtime;
  int driver;
  int device_count;
};

// Runs in the probe child. Each record is sent before the call it names, so
// after a crash the parent knows which call was reached.
void ReadVersions(const dx_gpu_probe_sink *sink,
                  unsigned /*selector*/) noexcept {
  Versions versions{ProbeCall::kRuntimeGetVersion, cudaSuccess, 0, 0, 0};
  dx_gpu_probe_write(sink, &versions, sizeof(versions));
  int runtime = 0;
  const cudaError_t runtime_status = cudaRuntimeGetVersion(&runtime);
  versions.runtime = dx_gpu::LinkedRuntime(runtime_status == cudaSuccess,
                                           runtime, CUDART_VERSION);
  versions.call = ProbeCall::kDriverGetVersion;
  dx_gpu_probe_write(sink, &versions, sizeof(versions));
  versions.status = cudaDriverGetVersion(&versions.driver);
  if (versions.status == cudaSuccess) {
    versions.call = ProbeCall::kGetDeviceCount;
    dx_gpu_probe_write(sink, &versions, sizeof(versions));
    versions.status = cudaGetDeviceCount(&versions.device_count);
  }
  dx_gpu_probe_write(sink, &versions, sizeof(versions));
}

void ProbeDevice(dx_gpu::Probe *probe) {
  Versions versions{ProbeCall::kProbeStart, cudaSuccess, probe->runtime,
                    probe->driver, probe->device_count};
  const unsigned long code =
      dx_gpu_probe(0, &ReadVersions, &versions, sizeof(versions));
  probe->runtime = versions.runtime;
  probe->driver = versions.driver;
  probe->device_count = versions.device_count;
  const char *const call = CallName(versions.call);
  if (code != 0) {
    std::ostringstream raised;
    raised << call << ": raised 0x" << std::hex << std::uppercase
           << std::setfill('0') << std::setw(kFaultCodeDigits) << code;
    probe->error = raised.str();
    return;
  }
  if (Failed(static_cast<cudaError_t>(versions.status), call, probe) ||
      probe->device_count <= 0) {
    return;
  }
  cudaDeviceProp props{};
  if (Failed(cudaGetDeviceProperties(&props, 0), "cudaGetDeviceProperties",
             probe)) {
    return;
  }
  probe->device_name = std::begin(props.name);
  probe->cc_major = props.major;
  probe->cc_minor = props.minor;
  probe->memory_bytes = props.totalGlobalMem;
}

bool WriteFacts(const std::string &json) {
  const std::string dir = Env("TEST_UNDECLARED_OUTPUTS_DIR");
  if (dir.empty()) {
    return true;
  }
  const std::string path = dir + "/gpu_facts.json";
  std::ofstream file(path);
  if (!file) {
    return false;
  }
  file << json << '\n';
  file.close();
  return !file.fail();
}

} // namespace

extern "C" bool dx_gpu_check(const char *name, const float *want,
                             const float *got, int n, double abs_tol,
                             double rel_tol) {
  const dx_gpu::Check check =
      dx_gpu::Compare(name, {want, got, n}, {abs_tol, rel_tol});
  Checks().push_back(check);
  return check.ok;
}

int main(int argc, char **argv) {
  try {
    if (dx_gpu_probe_child(argc, argv, &ReadVersions) != 0) {
      return 0;
    }
    dx_gpu_install_fault_handler();
    const dx_gpu::Declared declared{
        Env("DX_GPU_MIN_CC"),   Env("DX_GPU_MIN_DRIVER"),
        Env("DX_GPU_RUNTIME"),  dx_gpu_device_compute_capability(),
        dx_gpu_device_driver(),
    };
    dx_gpu::Probe probe;
    if (dx_gpu::DeclaredError(declared).empty()) {
      ProbeDevice(&probe);
    }
    if (dx_gpu::CheckDevice(probe, declared).status == dx_gpu::Status::kPass) {
      probe.main_result = dx_gpu_test_main();
      probe.ran = true;
      probe.checks = Checks();
    }
    const dx_gpu::Verdict verdict = dx_gpu::Classify(probe, declared);
    const std::string json = dx_gpu::FactsJson(probe, declared, verdict);
    std::cout << "dx-gpu-facts: " << json << '\n' << std::flush;
    if (!WriteFacts(json)) {
      std::cerr << "fail: cannot write gpu_facts.json\n";
      return 1;
    }
    if (verdict.status != dx_gpu::Status::kPass) {
      std::cerr << dx_gpu::StatusName(verdict.status) << ": " << verdict.reason
                << '\n';
      return 1;
    }
    return 0;
  } catch (...) {
    std::cerr << "fail: unexpected exception\n";
    return 1;
  }
}
