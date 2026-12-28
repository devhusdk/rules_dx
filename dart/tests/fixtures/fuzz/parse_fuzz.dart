import 'dart:typed_data';

import 'package:dx_fuzz_fixture/parser.dart';

void fuzzTarget(Uint8List data) {
  parse(data);
}
