# Flutter

This directory helps you build, run and test Flutter code with rules_dx.
The [Flutter page](https://devhusdk.github.io/rules_dx/docs/languages/flutter.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Setup

rules_dx depends on rules_flutter and registers its toolchains, so you need no
Flutter, Dart or Android SDK on your machine. Start a project:

```sh
dx init --apply demo-app
```

Your `MODULE.bazel` needs only `bazel_dep(name = "rules_dx")`. You add no
`rules_flutter` `bazel_dep`, no `flutter.toolchain` tag and no engine
`use_repo`. [`tests/consumer`](https://github.com/devhusdk/rules_dx/blob/main/flutter/tests/consumer) is a minimal project.

To use another Flutter SDK, add a `bazel_dep` on `rules_flutter`, declare the
SDK with a `flutter` tag and register the SDK toolchains yourself:

```python
flutter = use_extension("@rules_flutter//flutter:extensions.bzl", "flutter")
use_repo(flutter, "flutter_toolchains")

register_toolchains("@flutter_toolchains//:all")
```

Choose the SDK with `flutter.use_sdk` or with
`--@rules_flutter//flutter:sdk=<name>`. If the flag names an SDK and you did
not register those toolchains, the build fails and names
`register_toolchains`. The same holds when `flutter.use_sdk` chooses another
SDK and you do not register the toolchains: the build fails instead of using
the default SDK.

When your code imports pub packages, add a `pubspec.lock` and declare a hub
with the `pub` extension. A hub is a Bazel repository that holds one target
per locked package:

```python
pub = use_extension("@rules_dx//flutter:extensions.bzl", "pub")
pub.from_lock(
    name = "my_flutter_deps",
    lock = "//app:pubspec.lock",
)
use_repo(pub, "my_flutter_deps")
```

To write or refresh `pubspec.lock` for a package directory, run `pub get`
from the pinned Flutter SDK:

```sh
bazel run @rules_flutter//flutter/pub -- get --directory <dir>
```

## Quality

The [Dart](../dart/README.md#quality) tools check your Flutter sources.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:greet
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Flutter target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## API docs

`dx docs` runs the pinned `dart doc` on every `flutter_library` with a `lib/`
source. To build the docs of one library, run `bazel build //path:name.docs`.
The docs use the Dart package name. Set `docs_package` on the library to use
another one. `dart doc` is not available on `windows_arm64`, where
rules_flutter ships no SDK.

## Packaging

### Apps

- `flutter_web_app` builds the web bundle.
- `flutter_android_app` builds an Android app with `android_binary`, so no
  Gradle runs. `platforms` lists what the APK runs on: `android_arm64`, the
  default, `android_x86_64`, or both. It uses the Android SDK that rules_dx
  downloads.
- `flutter_ios_app` and every target it creates build only on a macOS host.
  Other hosts skip them as incompatible.
  The app is always a Flutter debug build. Build it with `-c dbg` to debug its
  native code or to attach `flutter_bazel`. Other builds leave out what these
  need.

Run either app on a device:

```sh
dx run //app:apk
dx run //app:ios_app -- --device "iPhone 16"
```

It installs the app and opens it. See
[Run a phone app](../docs/cli/commands/run.md#run-a-phone-app) for the flags.

An Android app `apk` also declares `:apk_unsigned_file`, the package to give
to [`android_sign`](../android/README.md#release-signing), and
`:apk_check_test`, which checks that package when you run `dx test`.

### Profile builds

To build a `flutter_application` in profile mode, write a transition that
sets `@rules_dx//flutter:profile` to `True` and `//command_line_option:compilation_mode`
to `opt`, and apply it to the app's label attribute.
