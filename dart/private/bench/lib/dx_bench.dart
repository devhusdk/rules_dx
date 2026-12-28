import 'dart:convert';
import 'dart:io';

import 'package:benchmark_harness/benchmark_harness.dart';

/// Measures each benchmark and writes the results as dx-bench/v1 JSON.
/// Without DX_BENCH=1 it runs each benchmark once and writes nothing.
void runBenchmarks(List<BenchmarkBase> benchmarks) {
  if (!_measuring) {
    for (final benchmark in benchmarks) {
      benchmark
        ..setup()
        ..run()
        ..teardown();
    }
    return;
  }
  _write([
    for (final benchmark in benchmarks)
      _result(benchmark.name, benchmark.measure()),
  ]);
}

/// [runBenchmarks] for benchmarks whose `run` is asynchronous.
Future<void> runAsyncBenchmarks(List<AsyncBenchmarkBase> benchmarks) async {
  if (!_measuring) {
    for (final benchmark in benchmarks) {
      await benchmark.setup();
      await benchmark.run();
      await benchmark.teardown();
    }
    return;
  }
  _write([
    for (final benchmark in benchmarks)
      _result(benchmark.name, await benchmark.measure()),
  ]);
}

bool get _measuring => Platform.environment['DX_BENCH'] == '1';

Map<String, Object> _result(String name, double micros) => {
  'name': name,
  'unit': 's',
  'mean': micros / 1e6,
  'stddev': 0.0,
  'iterations': 1,
};

void _write(List<Map<String, Object>> results) {
  final String? dir = Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
  if (dir == null) {
    throw StateError('TEST_UNDECLARED_OUTPUTS_DIR is not set');
  }
  File('$dir/dx-bench.json').writeAsStringSync(
    jsonEncode({'schema': 'dx-bench/v1', 'results': results}),
  );
}
