import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('exits before the suite ends', () {
    if (Platform.environment.containsKey('EXIT_EARLY')) {
      exit(0);
    }
  });
}
