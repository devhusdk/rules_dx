import 'dart:developer';
import 'dart:io';

import 'package:test/test.dart';

Future<void> attempt(String name, Future<Object?> Function() body) async {
  final watch = Stopwatch()..start();
  try {
    print('$name: ${await body()} (${watch.elapsedMilliseconds} ms)');
  } on Object catch (error, stack) {
    print('$name failed after ${watch.elapsedMilliseconds} ms: $error\n$stack');
  }
}

void main() {
  test('probe', () async {
    print('version ${Platform.version}');
    print('env ${Platform.environment.keys.toList()..sort()}');
    print('SystemRoot ${Platform.environment['SystemRoot']}');
    await attempt('lookup localhost', () => InternetAddress.lookup('localhost'));
    await attempt('lookup 127.0.0.1', () => InternetAddress.lookup('127.0.0.1'));
    for (final host in ['localhost', '127.0.0.1', '::1']) {
      await attempt('bind $host', () async {
        final server = await HttpServer.bind(host, 0);
        final port = server.port;
        await server.close();
        return port;
      });
    }
    await attempt('web server', () async {
      final info = await Service.controlWebServer(
        enable: true,
        silenceOutput: false,
      );
      return 'uri ${info.serverUri}';
    });
    await Future<void>.delayed(const Duration(seconds: 1));
    await attempt('info', () async => (await Service.getInfo()).serverUri);
  });
}
