import 'package:collection/collection.dart';

int lockTypeDirty() {
  final int same = const ListEquality<int>().equals([1], [1]);
  return same;
}
