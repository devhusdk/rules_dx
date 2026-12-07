import 'package:material_ui/material_ui.dart';

import '../l10n/app_localizations.dart';
import 'count_label.dart';
import 'parts_list.dart';
import 'parts_model.dart';
import 'tip_banner.dart';

/// The home page.
class HomePage extends StatelessWidget {
  /// Creates the page.
  const new({super.key, required this.model});

  /// The parts model.
  final PartsModel model;

  @override
  Widget build(BuildContext context) {
    final AppLocalizations l10n = AppLocalizations.of(context)!;
    return ListenableBuilder(
      listenable: model,
      builder: (context, _) => Scaffold(
        appBar: AppBar(title: Text(l10n.title)),
        body: Column(
          children: [
            TipBanner(index: model.count),
            CountLabel(count: model.count),
            Expanded(child: PartsList(parts: model.parts)),
          ],
        ),
        floatingActionButton: FloatingActionButton(
          onPressed: model.add,
          tooltip: l10n.addItem,
          child: const Icon(Icons.add),
        ),
      ),
    );
  }
}
