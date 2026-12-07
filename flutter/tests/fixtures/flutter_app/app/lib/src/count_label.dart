import 'package:material_ui/material_ui.dart';

import '../l10n/app_localizations.dart';

/// Shows the count.
class CountLabel extends StatelessWidget {
  /// Creates the label.
  const new({super.key, required this.count});

  /// The count.
  final int count;

  @override
  Widget build(BuildContext context) =>
      Text(AppLocalizations.of(context)!.count(count), key: const Key('count'));
}
