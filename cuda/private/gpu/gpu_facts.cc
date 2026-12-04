#include "cuda/private/gpu/gpu_facts.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <ios>
#include <limits>
#include <locale>
#include <optional>
#include <sstream>
#include <string>
#include <string_view>
#include <vector>

namespace dx_gpu {
namespace {

constexpr int kDecimalBase = 10;
constexpr int kPartLimit = 100000;
constexpr int kEncodedMajorUnit = 1000;
constexpr int kEncodedMinorUnit = 10;
constexpr unsigned kControlLimit = 0x20U;
constexpr unsigned kDelete = 0x7fU;
constexpr unsigned kNibbleBits = 4U;
constexpr unsigned kNibbleMask = 0xfU;
constexpr std::streamsize kNumberDigits = 9;

struct Version {
  int major;
  int minor;
};

std::optional<Version> ParseVersion(const std::string &text) {
  const size_t dot = text.find('.');
  if (dot == std::string::npos || dot == 0 || dot + 1 == text.size()) {
    return std::nullopt;
  }
  std::array<int, 2> parts{0, 0};
  size_t part = 0;
  for (size_t i = 0; i < text.size(); ++i) {
    const char digit = text.at(i);
    if (i == dot) {
      part = 1;
    } else if (digit >= '0' && digit <= '9' && parts.at(part) < kPartLimit) {
      parts.at(part) = (parts.at(part) * kDecimalBase) + (digit - '0');
    } else {
      return std::nullopt;
    }
  }
  return Version{parts.at(0), parts.at(1)};
}

Version ParseVersionOrZero(const std::string &text) {
  return ParseVersion(text).value_or(Version{0, 0});
}

int Rank(const Version &version) {
  return (version.major * kEncodedMajorUnit) + version.minor;
}

int EncodedRank(int encoded) {
  return Rank({
      encoded / kEncodedMajorUnit,
      (encoded % kEncodedMajorUnit) / kEncodedMinorUnit,
  });
}

std::string Quote(const std::string &text) {
  constexpr std::string_view kHex = "0123456789abcdef";
  std::string out = "\"";
  for (const char raw : text) {
    const unsigned byte = static_cast<unsigned char>(raw);
    if (byte == '"') {
      out += "\\\"";
    } else if (byte == '\\') {
      out += "\\\\";
    } else if (byte == '\n') {
      out += "\\n";
    } else if (byte == '\r') {
      out += "\\r";
    } else if (byte == '\t') {
      out += "\\t";
    } else if (byte < kControlLimit || byte == kDelete) {
      out += "\\u00";
      out += kHex.at(static_cast<size_t>(byte >> kNibbleBits));
      out += kHex.at(static_cast<size_t>(byte & kNibbleMask));
    } else {
      out += raw;
    }
  }
  return out + "\"";
}

std::string Number(double value) {
  if (!std::isfinite(value)) {
    return "null";
  }
  std::ostringstream out;
  out.imbue(std::locale::classic());
  out.precision(kNumberDigits);
  out << value;
  return out.str();
}

std::string VersionOrNull(int encoded) {
  return encoded > 0 ? Quote(CudaVersion(encoded)) : "null";
}

} // namespace

const char *StatusName(Status status) {
  switch (status) {
  case Status::kPass:
    return "pass";
  case Status::kUnavailable:
    return "unavailable";
  case Status::kUnsupported:
    return "unsupported";
  case Status::kFail:
    break;
  }
  return "fail";
}

std::string CudaVersion(int encoded) {
  return std::to_string(encoded / kEncodedMajorUnit) + "." +
         std::to_string((encoded % kEncodedMajorUnit) / kEncodedMinorUnit);
}

std::string CallError(const char *call, const CudaError &error) {
  std::string out = call != nullptr ? call : "";
  out += ": ";
  if (error.name != nullptr && *error.name != '\0') {
    return out + error.name;
  }
  return out + "cudaError " + std::to_string(error.status);
}

int LinkedRuntime(bool read_ok, int reported, int linked) {
  return read_ok && reported > 0 ? reported : linked;
}

std::string_view DeclaredError(const Declared &declared) {
  if (!ParseVersion(declared.min_compute_capability)) {
    return "DX_GPU_MIN_CC is missing or not X.Y";
  }
  if (!ParseVersion(declared.min_driver)) {
    return "DX_GPU_MIN_DRIVER is missing or not X.Y";
  }
  if (!ParseVersion(declared.runtime)) {
    return "DX_GPU_RUNTIME is missing or not X.Y";
  }
  if (!ParseVersion(declared.device_compute_capability)) {
    return "the declared GPU compute capability is missing or not X.Y";
  }
  if (!ParseVersion(declared.device_driver)) {
    return "the declared GPU driver is missing or not X.Y";
  }
  return "";
}

namespace {

Verdict DriverVerdict(const Probe &probe, const Declared &declared) {
  if (EncodedRank(probe.driver) <
      Rank(ParseVersionOrZero(declared.min_driver))) {
    return {
        Status::kUnsupported,
        "driver " + CudaVersion(probe.driver) + " is below " +
            declared.min_driver,
    };
  }
  return {Status::kPass, ""};
}

} // namespace

Verdict CheckDevice(const Probe &probe, const Declared &declared) {
  const std::string_view declared_error = DeclaredError(declared);
  if (!declared_error.empty()) {
    return {Status::kFail, std::string(declared_error)};
  }
  if (!probe.error.empty()) {
    if (probe.driver > 0) {
      Verdict driver = DriverVerdict(probe, declared);
      if (driver.status != Status::kPass) {
        return driver;
      }
    }
    return {Status::kUnavailable, probe.error};
  }
  if (probe.device_count <= 0) {
    return {Status::kUnavailable, "no CUDA device"};
  }
  if (Rank({probe.cc_major, probe.cc_minor}) !=
      Rank(ParseVersionOrZero(declared.device_compute_capability))) {
    return {
        Status::kFail,
        "device compute capability " + std::to_string(probe.cc_major) + "." +
            std::to_string(probe.cc_minor) + " is not the declared " +
            declared.device_compute_capability,
    };
  }
  if (EncodedRank(probe.driver) !=
      Rank(ParseVersionOrZero(declared.device_driver))) {
    return {
        Status::kFail,
        "driver " + CudaVersion(probe.driver) + " is not the declared " +
            declared.device_driver,
    };
  }
  if (Rank({probe.cc_major, probe.cc_minor}) <
      Rank(ParseVersionOrZero(declared.min_compute_capability))) {
    return {
        Status::kUnsupported,
        "device compute capability " + std::to_string(probe.cc_major) + "." +
            std::to_string(probe.cc_minor) + " is below " +
            declared.min_compute_capability,
    };
  }
  Verdict driver = DriverVerdict(probe, declared);
  if (driver.status != Status::kPass) {
    return driver;
  }
  if (EncodedRank(probe.runtime) !=
      Rank(ParseVersionOrZero(declared.runtime))) {
    return {
        Status::kUnsupported,
        "runtime " + CudaVersion(probe.runtime) + " is not " + declared.runtime,
    };
  }
  return {Status::kPass, ""};
}

Verdict Classify(const Probe &probe, const Declared &declared) {
  Verdict device = CheckDevice(probe, declared);
  if (device.status != Status::kPass) {
    return device;
  }
  if (!probe.ran) {
    return {Status::kFail, "dx_gpu_test_main did not run"};
  }
  if (probe.main_result != 0) {
    return {
        Status::kFail,
        "dx_gpu_test_main returned " + std::to_string(probe.main_result),
    };
  }
  if (probe.checks.empty()) {
    return {Status::kFail, "no checks recorded"};
  }
  for (const Check &check : probe.checks) {
    if (!check.ok) {
      return {Status::kFail, "check " + check.name + " failed"};
    }
  }
  return {
      Status::kPass,
      std::to_string(probe.checks.size()) + " checks passed",
  };
}

Check Compare(const char *name, const Samples &samples,
              const Tolerance &tolerance) {
  Check check;
  check.name = name != nullptr ? name : "";
  check.n = samples.n;
  check.abs_tol = tolerance.abs;
  check.rel_tol = tolerance.rel;
  if (samples.want == nullptr || samples.got == nullptr || samples.n <= 0) {
    check.max_abs_error = std::numeric_limits<double>::quiet_NaN();
    return check;
  }
  bool all_ok = true;
  double max_error = 0.0;
  for (int i = 0; i < samples.n; ++i) {
    const auto index = static_cast<size_t>(i);
    const auto want = static_cast<double>(samples.want[index]);
    const auto got = static_cast<double>(samples.got[index]);
    const double error = std::fabs(got - want);
    if (!std::isfinite(want) || !std::isfinite(got)) {
      all_ok = false;
      max_error = std::numeric_limits<double>::quiet_NaN();
      continue;
    }
    if (!(error <= tolerance.abs + (tolerance.rel * std::fabs(want)))) {
      all_ok = false;
    }
    max_error = std::max(max_error, error);
  }
  check.max_abs_error = max_error;
  check.ok = all_ok;
  return check;
}

std::string FactsJson(const Probe &probe, const Declared &declared,
                      const Verdict &verdict) {
  std::string out = R"({"schema":"dx.cuda.gpu_facts.v1")";
  out += ",\"status\":" + Quote(StatusName(verdict.status));
  out += ",\"reason\":" + Quote(verdict.reason);
  out += R"(,"declared":{"min_compute_capability":)" +
         Quote(declared.min_compute_capability) +
         ",\"min_driver\":" + Quote(declared.min_driver) +
         ",\"runtime\":" + Quote(declared.runtime) +
         ",\"device_compute_capability\":" +
         Quote(declared.device_compute_capability) +
         ",\"device_driver\":" + Quote(declared.device_driver) + "}";
  out += ",\"driver\":" + VersionOrNull(probe.driver);
  out += ",\"runtime\":" + VersionOrNull(probe.runtime);
  if (probe.error.empty() && probe.device_count > 0) {
    out += R"(,"device":{"name":)" + Quote(probe.device_name) +
           ",\"compute_capability\":" +
           Quote(std::to_string(probe.cc_major) + "." +
                 std::to_string(probe.cc_minor)) +
           ",\"memory_bytes\":" + std::to_string(probe.memory_bytes) + "}";
  } else {
    out += ",\"device\":null";
  }
  out += ",\"checks\":[";
  for (size_t i = 0; i < probe.checks.size(); ++i) {
    const Check &check = probe.checks.at(i);
    if (i > 0) {
      out += ',';
    }
    out += "{\"name\":" + Quote(check.name) +
           ",\"n\":" + std::to_string(check.n) +
           ",\"max_abs_error\":" + Number(check.max_abs_error) +
           ",\"abs_tol\":" + Number(check.abs_tol) +
           ",\"rel_tol\":" + Number(check.rel_tol) +
           ",\"ok\":" + (check.ok ? "true" : "false") + "}";
  }
  return out + "]}";
}

} // namespace dx_gpu
