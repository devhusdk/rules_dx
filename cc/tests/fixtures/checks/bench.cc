#include <benchmark/benchmark_api.h>
#include <benchmark/registration.h>
#include <benchmark/state.h>
#include <benchmark/utils.h>

#include "cc/tests/fixtures/checks/twice.h"

namespace {

void BM_Twice(benchmark::State &state) {
  for ([[maybe_unused]] const auto &iteration : state) {
    int value = Twice(2);
    benchmark::DoNotOptimize(value);
  }
}

BENCHMARK(BM_Twice);

} // namespace
