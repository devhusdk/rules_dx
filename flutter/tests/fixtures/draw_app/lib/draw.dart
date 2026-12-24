import 'dart:ui';

import 'package:flutter/foundation.dart';

import 'side.dart';

/// Paints one square with a shader.
Future<void> main() async {
  final FragmentProgram program = await FragmentProgram.fromAsset(
    'shaders/square.frag',
  );
  final recorder = PictureRecorder();
  Canvas(recorder).drawRect(
    const Rect.fromLTWH(0, 0, side, side),
    Paint()..shader = program.fragmentShader(),
  );
  final scene = SceneBuilder()
    ..addPicture(Offset.zero, recorder.endRecording());
  PlatformDispatcher.instance.views.first.render(scene.build());
  debugPrint('Painted a square of $side');
}
