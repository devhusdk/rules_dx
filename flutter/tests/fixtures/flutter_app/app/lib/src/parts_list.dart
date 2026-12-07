import 'package:material_ui/material_ui.dart';

/// Lists the parts.
class PartsList extends StatelessWidget {
  /// Creates the list.
  const new({super.key, required this.parts});

  /// The parts.
  final List<String> parts;

  @override
  Widget build(BuildContext context) => ListView.builder(
    itemCount: parts.length,
    itemBuilder: (context, index) => ListTile(title: Text(parts[index])),
  );
}
