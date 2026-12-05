import 'package:flutter/material.dart';

/// Lists the parts.
class PartsList extends StatelessWidget {
  /// Creates the list.
  const PartsList({super.key, required this.parts});

  /// The parts.
  final List<String> parts;

  @override
  Widget build(BuildContext context) => ListView.builder(
    itemCount: parts.length,
    itemBuilder: (context, index) => ListTile(title: Text(parts[index])),
  );
}
