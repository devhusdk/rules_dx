import 'dart:convert';
import 'dart:io';

import 'package:runfiles/runfiles.dart';

import 'src/instrument_ast.dart';

Future<void> main(List<String> arguments) async {
  final String configPath = arguments.first;
  final List<String> args = arguments.sublist(1);
  final runfiles = Runfiles.create();
  String resolve(String path) => runfiles.rlocation(path);
  final config = jsonDecode(
    File(resolve(configPath)).readAsStringSync(),
  ) as Map<String, Object?>;
  final String? temporary = Platform.environment['TEST_TMPDIR'];
  final Directory work =
      (temporary == null ? Directory.systemTemp : Directory(temporary))
          .createTempSync('dx_fuzz_');

  final instrumentor = AstInstrumentor();
  final packages = <Map<String, Object?>>[];
  for (final entry in config['packages']! as List<Object?>) {
    final package = entry! as Map<String, Object?>;
    final name = package['name']! as String;
    String root = resolve(package['root']! as String);
    if (package['instrument']! as bool) {
      final copy = '${work.path}/packages/$name';
      _instrument(instrumentor, name, '$root/lib', '$copy/lib');
      root = copy;
    }
    packages.add({
      'name': name,
      'rootUri': Uri.directory(root).toString(),
      'packageUri': 'lib/',
      if (package['languageVersion'] != '')
        'languageVersion': package['languageVersion'],
    });
  }
  final packageConfig = File('${work.path}/package_config.json')
    ..writeAsStringSync(jsonEncode({'configVersion': 2, 'packages': packages}));

  final harness = Uri.file(resolve(config['harness']! as String));
  final entrypoint = File('${work.path}/entrypoint.dart')
    ..writeAsStringSync('''
import 'package:fuzz/src/fuzz_runtime.dart';
import '$harness' as harness;

void main(List<String> args) {
  FuzzRuntime.runDriver(harness.fuzzTarget, fuzzerArgs: args);
}
''');

  final dictionary = File('${work.path}/auto.dict')
    ..writeAsStringSync(formatFuzzDictionary(instrumentor.dictionaryTokens));
  final Process process = await Process.start(
    resolve(config['dart']! as String),
    [
      '--enable-asserts',
      '--packages=${packageConfig.path}',
      entrypoint.path,
      if (instrumentor.dictionaryTokens.isNotEmpty &&
          !args.any((arg) => arg.startsWith('-dict=')))
        '-dict=${dictionary.path}',
      ...args,
    ],
    environment: {
      'FUZZ_MODE': 'cgf',
      'FUZZ_KEEP_GOING': '0',
      'FUZZ_LIB_PATH': resolve(config['engine']! as String),
    },
    mode: ProcessStartMode.inheritStdio,
  );
  final int code = await process.exitCode;
  work.deleteSync(recursive: true);
  exit(code);
}

void _instrument(
  AstInstrumentor instrumentor,
  String package,
  String source,
  String destination,
) {
  final directory = Directory(source);
  if (!directory.existsSync()) {
    return;
  }
  for (final File file
      in directory.listSync(recursive: true).whereType<File>()) {
    final String relative = file.path.substring(source.length + 1);
    final target = File('$destination/$relative');
    target.parent.createSync(recursive: true);
    if (relative.endsWith('.dart')) {
      target.writeAsStringSync(
        instrumentor.instrumentSource(
          file.readAsStringSync(),
          filePath: 'package:$package/$relative',
        ),
      );
    } else {
      file.copySync(target.path);
    }
  }
}
