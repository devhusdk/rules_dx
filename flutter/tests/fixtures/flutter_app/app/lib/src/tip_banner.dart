import 'package:flutter/material.dart';

import 'tips.g.dart';

/// Shows a tip.
class TipBanner extends StatelessWidget {
  /// Creates the banner.
  const TipBanner({super.key, required this.index});

  /// The tip index.
  final int index;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(8),
    child: Text(
      tips[index % tips.length],
      style: const TextStyle(fontFamily: 'DxSquare'),
    ),
  );
}
