import 'dart:typed_data';

/// Throws on input that starts with FUZZ.
void parse(Uint8List data) {
  if (data.length < 4) {
    return;
  }
  if (data[0] == 0x46) {
    if (data[1] == 0x55) {
      if (data[2] == 0x5a) {
        if (data[3] == 0x5a) {
          throw StateError('planted bug');
        }
      }
    }
  }
}
