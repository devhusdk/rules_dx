import 'dart:convert';

import 'package:cupertino_ui/cupertino_ui.dart';
import 'package:flutter_localizations/flutter_localizations.dart'
    show GlobalWidgetsLocalizations;
import 'package:material_ui/material_ui.dart';

import 'l10n/app_localizations.dart';
import 'src/home_page.dart';
import 'src/parts_model.dart';

/// Loads the model from the bundled items.
Future<PartsModel> loadModel(AssetBundle bundle) async {
  final data = jsonDecode(
    await bundle.loadString('assets/items.json'),
  ) as Map<String, Object?>;
  return PartsModel((data['items']! as List<Object?>).cast<String>());
}

/// The parts app.
class PartsApp extends StatelessWidget {
  /// Creates the app.
  const new({super.key, required this.model, this.locale});

  /// The parts model.
  final PartsModel model;

  /// The locale override.
  final Locale? locale;

  @override
  Widget build(BuildContext context) => MaterialApp(
    theme: ThemeData(fontFamily: 'DxSquare'),
    locale: locale,
    localizationsDelegates: const [
      AppLocalizations.delegate,
      GlobalMaterialLocalizations.delegate,
      GlobalWidgetsLocalizations.delegate,
      GlobalCupertinoLocalizations.delegate,
    ],
    supportedLocales: AppLocalizations.supportedLocales,
    home: HomePage(model: model),
  );
}
