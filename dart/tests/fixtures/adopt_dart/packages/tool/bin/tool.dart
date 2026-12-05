import 'dart:io';

import 'package:args/args.dart';
import 'package:greet/greet.dart';

void main(List<String> arguments) {
  final parser = ArgParser()..addOption('name', defaultsTo: 'world');
  final ArgResults results = parser.parse(arguments);
  stdout.writeln(greet(results['name'] as String));
}
