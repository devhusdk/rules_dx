import 'dart:io';

import 'package:greet/greet.dart';
import 'package:runfiles/runfiles.dart';

void main() {
  final String path = Runfiles.create().rlocation(
    '_main/dart/tests/fixtures/runtime/data/name.txt',
  );
  final String name = File(path).readAsStringSync().trim();
  stdout.writeln(greet(const String.fromEnvironment('GREETING'), name));
}
