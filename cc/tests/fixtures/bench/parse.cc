#include <benchmark/benchmark_api.h>
#include <benchmark/registration.h>
#include <benchmark/state.h>
#include <benchmark/utils.h>

#include <string>

namespace {

void BM_Parse(benchmark::State &state) {
  const std::string input = "12345";
  for ([[maybe_unused]] const auto &iteration : state) {
    int value = std::stoi(input);
    benchmark::DoNotOptimize(value);
  }
}

BENCHMARK(BM_Parse);
BENCHMARK(BM_Parse)->Name(R"(BM_Parse/"a,b"\c)");

} // namespace
