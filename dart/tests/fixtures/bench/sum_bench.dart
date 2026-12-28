import 'dart:io';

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

/// Counts its runs.
class CountBench extends BenchmarkBase {
  /// Creates the benchmark.
  new() : super('count');

  /// The number of runs.
  int runs = 0;

  @override
  void run() {
    runs++;
  }
}

void main() {
  final count = CountBench();
  runBenchmarks([SumBench(), count]);
  if ((count.runs == 1) == (Platform.environment['DX_BENCH'] == '1')) {
    throw StateError('${count.runs} runs');
  }
}
