import 'dart:io';

import 'package:benchmark_harness/benchmark_harness.dart';
import 'package:dx_bench/dx_bench.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// Pumps a row of boxes.
class PumpBench extends AsyncBenchmarkBase {
  /// Creates the benchmark.
  new(this.tester) : super('pump_row');

  /// Drives the widget tree.
  final WidgetTester tester;

  /// The number of runs.
  int runs = 0;

  @override
  Future<void> run() async {
    runs++;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Row(
          children: [
            for (var i = 0; i < 100; i++)
              SizedBox(key: ValueKey('$runs-$i'), width: 1),
          ],
        ),
      ),
    );
  }
}

void main() {
  testWidgets('pumps', (tester) async {
    final pump = PumpBench(tester);
    await runAsyncBenchmarks([pump]);
    expect(tester.takeException(), isNull);
    expect(pump.runs == 1, Platform.environment['DX_BENCH'] != '1');
  });
}
