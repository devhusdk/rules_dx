import 'package:flutter/widgets.dart';

/// Runs the probe.
void main() {
  runApp(const Probe());
}

/// Probe widget.
class Probe extends StatelessWidget {
  /// Creates the probe.
  const Probe({super.key});

  @override
  Widget build(final BuildContext context) => const Directionality(
    textDirection: TextDirection.ltr,
    child: Text('dx flutter probe'),
  );
}
