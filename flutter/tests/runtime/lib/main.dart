import 'package:flutter/widgets.dart';

void main() {
  runApp(const Probe());
}

class Probe extends StatelessWidget {
  const new({super.key});

  @override
  Widget build(BuildContext context) => const Directionality(
    textDirection: TextDirection.ltr,
    child: Text('dx flutter probe'),
  );
}
