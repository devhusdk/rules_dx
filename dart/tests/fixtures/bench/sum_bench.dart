import 'package:benchmark_harness/benchmark_harness.dart';
import 'package:dx_bench/dx_bench.dart';

/// Adds the first thousand integers.
class SumBench extends BenchmarkBase {
  /// Creates the benchmark.
  new() : super('sum');

  /// The running sum.
  int total = 0;

  @override
  void run() {
    for (var i = 0; i < 1000; i++) {
      total += i;
    }
  }
}

void main() {
  runBenchmarks([SumBench()]);
}
