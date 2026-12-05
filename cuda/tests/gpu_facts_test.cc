#include "cuda/private/gpu/gpu_facts.h"

#include <array>
#include <cmath>
#include <limits>
#include <string>

#include "gtest/gtest.h"

namespace dx_gpu {
namespace {

constexpr int kDriver134 = 13040;
constexpr int kDriver129 = 12090;
constexpr int kRuntime130 = 13000;
constexpr int kBlackwellMajor = 12;
constexpr int kAmpereMajor = 8;
constexpr int kAmpereMinorLow = 6;
constexpr int kAmpereMinorHigh = 9;
constexpr unsigned long long kMemoryBytes = 17094475776ULL;
constexpr double kHalf = 0.5;
constexpr double kTenth = 0.1;
constexpr double kQuarter = 0.25;
constexpr double kAbsTol = 1e-05;
constexpr double kRelTol = 1e-06;
constexpr double kNaN = std::numeric_limits<double>::quiet_NaN();
constexpr float kNaNf = std::numeric_limits<float>::quiet_NaN();
constexpr float kSecondSample = 2.0F;
constexpr float kEdgeGotLow = 1.5F;
constexpr float kEdgeGotHigh = 110.5F;
constexpr double kEdgeError = 10.5;
constexpr float kOverGot = 110.75F;
constexpr double kOverError = 10.75;
constexpr int kNoDeviceStatus = 100;
constexpr int kUnknownStatus = 35;
constexpr int kLinked132 = 13020;

Declared Saxpy() { return Declared{"8.9", "13.0", "13.4", "12.0", "13.4"}; }

Declared SaxpyOn(const char *compute_capability, const char *driver) {
  Declared declared = Saxpy();
  declared.device_compute_capability = compute_capability;
  declared.device_driver = driver;
  return declared;
}

Probe Rtx() {
  Probe probe;
  probe.device_count = 1;
  probe.driver = kDriver134;
  probe.runtime = kDriver134;
  probe.device_name = "NVIDIA GeForce RTX 5070 Ti";
  probe.cc_major = kBlackwellMajor;
  probe.cc_minor = 0;
  probe.memory_bytes = kMemoryBytes;
  probe.ran = true;
  Check check;
  check.name = "saxpy";
  check.n = 4;
  check.ok = true;
  probe.checks.push_back(check);
  return probe;
}

TEST(Classify, PassesWhenEveryCheckPasses) {
  const Verdict verdict = Classify(Rtx(), Saxpy());
  EXPECT_EQ(verdict.status, Status::kPass);
  EXPECT_EQ(verdict.reason, "1 checks passed");
}

TEST(Classify, FailsOnAFailedCheck) {
  Probe probe = Rtx();
  probe.checks.at(0).ok = false;
  const Verdict verdict = Classify(probe, Saxpy());
  EXPECT_EQ(verdict.status, Status::kFail);
  EXPECT_EQ(verdict.reason, "check saxpy failed");
}

TEST(Classify, FailsOnANonZeroTestMain) {
  Probe probe = Rtx();
  probe.main_result = 3;
  EXPECT_EQ(Classify(probe, Saxpy()).reason, "dx_gpu_test_main returned 3");
}

TEST(Classify, FailsWithZeroChecks) {
  Probe probe = Rtx();
  probe.checks.clear();
  const Verdict verdict = Classify(probe, Saxpy());
  EXPECT_EQ(verdict.status, Status::kFail);
  EXPECT_EQ(verdict.reason, "no checks recorded");
}

TEST(Classify, FailsWhenTheTestMainDidNotRun) {
  Probe probe = Rtx();
  probe.ran = false;
  EXPECT_EQ(Classify(probe, Saxpy()).status, Status::kFail);
}

TEST(Classify, FailsOnAMissingDeclaration) {
  Declared declared = Saxpy();
  declared.min_driver = "";
  const Verdict verdict = Classify(Rtx(), declared);
  EXPECT_EQ(verdict.status, Status::kFail);
  EXPECT_EQ(verdict.reason, "DX_GPU_MIN_DRIVER is missing or not X.Y");
  declared = Saxpy();
  declared.min_compute_capability = "8.x";
  EXPECT_EQ(Classify(Rtx(), declared).reason,
            "DX_GPU_MIN_CC is missing or not X.Y");
  declared = Saxpy();
  declared.runtime = "13";
  EXPECT_EQ(Classify(Rtx(), declared).reason,
            "DX_GPU_RUNTIME is missing or not X.Y");
}

TEST(Classify, FailsOnAMissingDeclaredDevice) {
  const Verdict verdict = Classify(Rtx(), SaxpyOn("", ""));
  EXPECT_EQ(verdict.status, Status::kFail);
  EXPECT_EQ(verdict.reason,
            "the declared GPU compute capability is missing or not X.Y");
  EXPECT_EQ(Classify(Rtx(), SaxpyOn("12.0", "13")).reason,
            "the declared GPU driver is missing or not X.Y");
}

TEST(Classify, FailsOnADeviceOtherThanTheDeclaredOne) {
  const Verdict verdict = Classify(Rtx(), SaxpyOn("8.9", "13.4"));
  EXPECT_EQ(verdict.status, Status::kFail);
  EXPECT_EQ(verdict.reason,
            "device compute capability 12.0 is not the declared 8.9");
  Probe probe = Rtx();
  probe.ran = false;
  probe.checks.clear();
  EXPECT_EQ(CheckDevice(probe, SaxpyOn("8.9", "13.4")).status, Status::kFail);
}

TEST(Classify, FailsOnADriverOtherThanTheDeclaredOne) {
  const Verdict verdict = Classify(Rtx(), SaxpyOn("12.0", "13.2"));
  EXPECT_EQ(verdict.status, Status::kFail);
  EXPECT_EQ(verdict.reason, "driver 13.4 is not the declared 13.2");
}

TEST(Classify, NoDeviceIsUnavailable) {
  Probe probe = Rtx();
  probe.device_count = 0;
  const Verdict verdict = Classify(probe, Saxpy());
  EXPECT_EQ(verdict.status, Status::kUnavailable);
  EXPECT_EQ(verdict.reason, "no CUDA device");
  EXPECT_EQ(Classify(probe, SaxpyOn("12.0", "13.2")).status,
            Status::kUnavailable);
}

TEST(Classify, AFailingCudaCallIsUnavailable) {
  Probe probe = Rtx();
  probe.error = "cudaGetDeviceCount: cudaErrorInsufficientDriver";
  const Verdict verdict = Classify(probe, Saxpy());
  EXPECT_EQ(verdict.status, Status::kUnavailable);
  EXPECT_EQ(verdict.reason, "cudaGetDeviceCount: cudaErrorInsufficientDriver");
}

TEST(Classify, AFailingCudaCallWithOldDriverIsUnsupported) {
  Probe probe = Rtx();
  probe.driver = kDriver129;
  probe.error = "cudaGetDeviceCount: cudaErrorInsufficientDriver";
  const Verdict verdict = Classify(probe, Saxpy());
  EXPECT_EQ(verdict.status, Status::kUnsupported);
  EXPECT_EQ(verdict.reason, "driver 12.9 is below 13.0");
}

TEST(Classify, LowComputeCapabilityIsUnsupported) {
  Probe probe = Rtx();
  probe.cc_major = kAmpereMajor;
  probe.cc_minor = kAmpereMinorLow;
  const Verdict verdict = Classify(probe, SaxpyOn("8.6", "13.4"));
  EXPECT_EQ(verdict.status, Status::kUnsupported);
  EXPECT_EQ(verdict.reason, "device compute capability 8.6 is below 8.9");
  probe.cc_minor = kAmpereMinorHigh;
  EXPECT_EQ(Classify(probe, SaxpyOn("8.9", "13.4")).status, Status::kPass);
}

TEST(Classify, LowDriverIsUnsupported) {
  Probe probe = Rtx();
  probe.driver = kDriver129;
  const Verdict verdict = Classify(probe, SaxpyOn("12.0", "12.9"));
  EXPECT_EQ(verdict.status, Status::kUnsupported);
  EXPECT_EQ(verdict.reason, "driver 12.9 is below 13.0");
}

TEST(Classify, OtherRuntimeIsUnsupported) {
  Probe probe = Rtx();
  probe.runtime = kRuntime130;
  const Verdict verdict = Classify(probe, Saxpy());
  EXPECT_EQ(verdict.status, Status::kUnsupported);
  EXPECT_EQ(verdict.reason, "runtime 13.0 is not 13.4");
}

TEST(Classify, CheckDeviceIgnoresTheRun) {
  Probe probe = Rtx();
  probe.ran = false;
  probe.checks.clear();
  EXPECT_EQ(CheckDevice(probe, Saxpy()).status, Status::kPass);
}

TEST(Compare, AcceptsTheToleranceBoundary) {
  const std::array<float, 2> want = {1.0F, 100.0F};
  const std::array<float, 2> got = {kEdgeGotLow, kEdgeGotHigh};
  const Check check =
      Compare("edge", {want.data(), got.data(), 2}, {kHalf, kTenth});
  EXPECT_TRUE(check.ok);
  EXPECT_DOUBLE_EQ(check.max_abs_error, kEdgeError);
  EXPECT_EQ(check.n, 2);
}

TEST(Compare, RejectsBeyondTheTolerance) {
  const std::array<float, 1> want = {100.0F};
  const std::array<float, 1> got = {kOverGot};
  const Check check =
      Compare("over", {want.data(), got.data(), 1}, {kHalf, kTenth});
  EXPECT_FALSE(check.ok);
  EXPECT_DOUBLE_EQ(check.max_abs_error, kOverError);
}

TEST(Compare, RejectsNaN) {
  const std::array<float, 2> want = {1.0F, 2.0F};
  const std::array<float, 2> got = {kNaNf, kSecondSample};
  const Check check = Compare("nan", {want.data(), got.data(), 2}, {1.0, 1.0});
  EXPECT_FALSE(check.ok);
  EXPECT_TRUE(std::isnan(check.max_abs_error));
}

TEST(Compare, RejectsAMissingResult) {
  const std::array<float, 1> want = {1.0F};
  EXPECT_FALSE(Compare("launch", {want.data(), nullptr, 1}, {1.0, 1.0}).ok);
  EXPECT_FALSE(Compare("empty", {want.data(), want.data(), 0}, {1.0, 1.0}).ok);
}

TEST(FactsJson, WritesEveryField) {
  Probe probe = Rtx();
  probe.checks.at(0).max_abs_error = kQuarter;
  probe.checks.at(0).abs_tol = kAbsTol;
  probe.checks.at(0).rel_tol = kRelTol;
  const std::string json = FactsJson(probe, Saxpy(), Classify(probe, Saxpy()));
  EXPECT_EQ(json,
            "{\"schema\":\"dx.cuda.gpu_facts.v1\",\"status\":\"pass\","
            "\"reason\":\"1 checks passed\",\"declared\":{"
            "\"min_compute_capability\":\"8.9\",\"min_driver\":\"13.0\","
            "\"runtime\":\"13.4\",\"device_compute_capability\":\"12.0\","
            "\"device_driver\":\"13.4\"},\"driver\":\"13.4\","
            "\"runtime\":\"13.4\","
            "\"device\":{\"name\":\"NVIDIA GeForce RTX 5070 Ti\","
            "\"compute_capability\":\"12.0\",\"memory_bytes\":17094475776},"
            "\"checks\":[{\"name\":\"saxpy\",\"n\":4,\"max_abs_error\":0.25,"
            "\"abs_tol\":1e-05,\"rel_tol\":1e-06,\"ok\":true}]}");
}

TEST(FactsJson, EscapesTheDeviceName) {
  Probe probe = Rtx();
  probe.device_name = "a\"b\\c\nd\x01";
  const std::string json = FactsJson(probe, Saxpy(), Classify(probe, Saxpy()));
  EXPECT_NE(json.find("\"name\":\"a\\\"b\\\\c\\nd\\u0001\""),
            std::string::npos);
}

TEST(FactsJson, WritesNullsWithoutADevice) {
  Probe probe;
  probe.error = "cudaGetDeviceCount: cudaErrorNoDevice";
  const std::string json = FactsJson(probe, Saxpy(), Classify(probe, Saxpy()));
  EXPECT_NE(json.find("\"status\":\"unavailable\""), std::string::npos);
  EXPECT_NE(json.find("\"driver\":null,\"runtime\":null,\"device\":null,"
                      "\"checks\":[]"),
            std::string::npos);
}

TEST(FactsJson, WritesNullForNaN) {
  Probe probe = Rtx();
  probe.checks.at(0).max_abs_error = kNaN;
  const std::string json = FactsJson(probe, Saxpy(), Classify(probe, Saxpy()));
  EXPECT_NE(json.find("\"max_abs_error\":null"), std::string::npos);
}

TEST(StatusName, NamesEveryStatus) {
  EXPECT_STREQ(StatusName(Status::kPass), "pass");
  EXPECT_STREQ(StatusName(Status::kFail), "fail");
  EXPECT_STREQ(StatusName(Status::kUnavailable), "unavailable");
  EXPECT_STREQ(StatusName(Status::kUnsupported), "unsupported");
}

TEST(CallError, NamesTheCall) {
  EXPECT_EQ(CallError("cudaGetDeviceCount",
                      {"cudaErrorNoDevice", kNoDeviceStatus}),
            "cudaGetDeviceCount: cudaErrorNoDevice");
}

TEST(CallError, FallsBackToTheCodeForANullName) {
  EXPECT_EQ(CallError("cudaGetDeviceCount", {nullptr, kUnknownStatus}),
            "cudaGetDeviceCount: cudaError 35");
  EXPECT_EQ(CallError(nullptr, {nullptr, kUnknownStatus}), ": cudaError 35");
}

TEST(CallError, FallsBackForAnEmptyName) {
  EXPECT_EQ(CallError("cudaDriverGetVersion", {"", 3}),
            "cudaDriverGetVersion: cudaError 3");
}

TEST(LinkedRuntime, KeepsAReportedVersion) {
  EXPECT_EQ(LinkedRuntime(true, kDriver134, kLinked132), kDriver134);
}

TEST(LinkedRuntime, FallsBackWhenTheReadFails) {
  EXPECT_EQ(LinkedRuntime(false, 0, kDriver134), kDriver134);
  EXPECT_EQ(LinkedRuntime(true, 0, kDriver134), kDriver134);
}

TEST(FactsJson, WritesTheLinkedRuntimeWithoutADriver) {
  Probe probe;
  probe.runtime = kDriver134;
  probe.driver = 0;
  probe.error = "cudaGetDeviceCount: cudaErrorInsufficientDriver";
  const std::string json = FactsJson(probe, Saxpy(), Classify(probe, Saxpy()));
  EXPECT_NE(json.find("\"status\":\"unavailable\""), std::string::npos);
  EXPECT_NE(json.find("\"driver\":null,\"runtime\":\"13.4\""),
            std::string::npos);
}

} // namespace
} // namespace dx_gpu
