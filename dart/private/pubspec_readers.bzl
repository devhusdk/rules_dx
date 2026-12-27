"""The pubspec reader of each host, from the Dart SDK the build uses, for rules_dart."""

visibility("@rules_dart//dart/pub/private/pubspec_reader")

PUBSPEC_READERS = {
    "linux-arm64": Label("@pubspec_reader-linux-arm64//:pubspec_reader"),
    "linux-x64": Label("@pubspec_reader-linux-x64//:pubspec_reader"),
    "macos-arm64": Label("@pubspec_reader-macos-arm64//:pubspec_reader"),
    "macos-x64": Label("@pubspec_reader-macos-x64//:pubspec_reader"),
    "windows-arm64": Label("@pubspec_reader-windows-arm64//:pubspec_reader.exe"),
    "windows-x64": Label("@pubspec_reader-windows-x64//:pubspec_reader.exe"),
}
