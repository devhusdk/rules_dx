# Adopt Dart example

Pub workspace with a `greet` library and a `tool` binary that uses `package:args`.

```sh
bazel run @rules_dx//dx/launch:dx -- init //dart/tests/fixtures/adopt_dart/...
bazel run @rules_dx//dx/launch:dx -- generate //dart/tests/fixtures/adopt_dart/...
bazel build //dart/tests/fixtures/adopt_dart/...
bazel test //dart/tests/fixtures/adopt_dart/...
bazel run //dart/tests/fixtures/adopt_dart/packages/tool -- --name dart
```

The `greet_test` test passes. In your own repository, declare your `pubspec.lock` and
hub with the `pub` extension from `@rules_dx//dart:extensions.bzl`; Gazelle reads both from there.
