import 'dart:io';

import 'package:args/args.dart';
import 'package:args/command_runner.dart';
import 'package:colorize_lumberdash/colorize_lumberdash.dart';
import 'package:dart_apitool/api_tool_cli.dart';
import 'package:lumberdash/lumberdash.dart';

Future<void> main(final List<String> arguments) async {
  putLumberdashToWork(withClients: [ColorizeLumberdash()]);
  final runner =
      CommandRunner<int>('dart-apitool', '''
dart-apitool (${ColorUtils.bold(await getOwnVersion())})

A set of utilities for Package APIs.
''')
        ..argParser.addFlag(
          'version',
          abbr: 'v',
          help: 'Prints the version of this tool.',
          negatable: false,
        )
        ..addCommand(DiffCommand())
        ..addCommand(ExtractCommand());
  try {
    final ArgResults argParseResult = runner.argParser.parse(arguments);
    if (argParseResult['version'] as bool) {
      stdout.writeln(await getOwnVersion());
      exit(0);
    }
    final int? exitCode = await runner.run(arguments);
    exit(exitCode ?? -1);
  } on Exception catch (e) {
    final String errorMessage = ColorUtils.redError(e.toString());
    final String errorPrefix = ColorUtils.boldRedError('Error:');
    stderr.writeln('$errorPrefix $errorMessage');
    exit(1);
  }
}
