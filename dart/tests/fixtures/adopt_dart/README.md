# Adopt Dart example

Pub workspace with a `greet` library and a `tool` binary that uses `package:args`.

```sh
bazel run @rules_dx//dx/launch:dx -- init //dart/tests/fixtures/adopt_dart/...
bazel run @rules_dx//dx/launch:dx -- generate //dart/tests/fixtures/adopt_dart/...
bazel build //dart/tests/fixtures/adopt_dart/...
bazel test //dart/tests/fixtures/adopt_dart/...
bazel run //dart/tests/fixtures/adopt_dart/packages/tool -- --name dart
```

The `greet_test` test passes. The `# gazelle:dx_external` directive in `BUILD.bazel` points
Gazelle at the lock in `dart/private/deps`. In your own repository, point it at your own
`pubspec.lock` and at the hub you declare with the `pub` extension from `@rules_dx//dart:extensions.bzl`.
