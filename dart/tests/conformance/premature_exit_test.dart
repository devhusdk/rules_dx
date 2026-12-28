import 'dart:io';

import 'package:test/test.dart';

void main() {
  test('exits', () {
    if (Platform.environment.containsKey('EXIT_EARLY')) {
      exit(int.parse(Platform.environment['EXIT_WITH'] ?? '0'));
    }
  });

  test('runs_after', () {
    expect(1 + 1, 2);
  });
}
