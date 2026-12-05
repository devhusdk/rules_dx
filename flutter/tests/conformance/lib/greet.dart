import 'package:flutter/widgets.dart';

/// Greets a name.
String greet(final String name) => 'hello $name';

/// Greets the world.
class Greeting extends StatelessWidget {
  /// Creates the widget.
  const Greeting({super.key});

  @override
  Widget build(final BuildContext context) =>
      Text(greet('world'), textDirection: TextDirection.ltr);
}
