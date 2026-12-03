import 'dart:io';

import 'package:collection/collection.dart';

void main() {
  stdout.writeln(['hello', 'lock'].whereNot((word) => word.isEmpty).join(' '));
}
