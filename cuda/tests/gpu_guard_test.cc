#include "cuda/private/gpu/gpu_guard.h"

#include "gtest/gtest.h"

#ifdef _WIN32
#include <windows.h>

#include <errhandlingapi.h>
#include <minwinbase.h>
#endif

namespace {

constexpr unsigned kReport = 0;
#ifdef _WIN32
constexpr unsigned kReportThenFault = 1;
#endif
constexpr int kNoRecord = -1;
constexpr int kReached = 7;

void ProbeOutsideGtestSoItsFaultIsUncaught(const dx_gpu_probe_sink *sink,
                                           unsigned selector) noexcept {
  const int reached = kReached;
  dx_gpu_probe_write(sink, &reached, sizeof(reached));
#ifdef _WIN32
  if (selector == kReportThenFault) {
    RaiseException(EXCEPTION_ACCESS_VIOLATION, 0, 0, nullptr);
  }
#else
  static_cast<void>(selector);
#endif
}

TEST(GpuGuardTest, CleanProbeReturnsZeroAndRecord) {
  int record = kNoRecord;
  EXPECT_EQ(dx_gpu_probe(kReport, &ProbeOutsideGtestSoItsFaultIsUncaught,
                         &record, sizeof(record)),
            0UL);
  EXPECT_EQ(record, kReached);
}

#ifdef _WIN32
TEST(GpuGuardTest, FaultingProbeReturnsCodeAndLastRecord) {
  int record = kNoRecord;
  EXPECT_EQ(dx_gpu_probe(kReportThenFault,
                         &ProbeOutsideGtestSoItsFaultIsUncaught, &record,
                         sizeof(record)),
            static_cast<unsigned long>(EXCEPTION_ACCESS_VIOLATION));
  EXPECT_EQ(record, kReached);
}
#endif

} // namespace

int main(int argc, char **argv) {
  if (dx_gpu_ran_as_probe_child(argc, argv,
                                &ProbeOutsideGtestSoItsFaultIsUncaught) != 0) {
    return 0;
  }
  testing::InitGoogleTest(&argc, argv);
  return RUN_ALL_TESTS();
}
