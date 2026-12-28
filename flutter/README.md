# Flutter

This directory helps you build, run and test Flutter code with rules_dx.
The [Flutter page](https://devhusdk.github.io/rules_dx/docs/languages/flutter.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Setup

rules_dx registers the Flutter toolchains, so you need no Flutter, Dart or
Android SDK on your machine. Start a project:

```sh
dx init --apply demo-app
```

Your `MODULE.bazel` needs only `bazel_dep(name = "rules_dx")`.
[`tests/consumer`](https://github.com/devhusdk/rules_dx/blob/main/flutter/tests/consumer) is a minimal project.
To use another Flutter version, see [Toolchain](#toolchain).

### Pub packages

List the packages in the `pubspec.yaml` of your app. Then:

1. Write `pubspec.lock` with `pub get` from the pinned Flutter SDK. Run it again
   when you change the packages by hand:

   ```sh
   bazel run @rules_dx//flutter:pub -- get --directory app
   ```

2. Run `dx generate --apply`. It adds the `@pub_deps` hub to `MODULE.bazel` and
   the packages that you import to `deps`. A hub is a Bazel repository that
   holds one target per locked package:

   ```python
   pub = use_extension("@rules_dx//flutter:extensions.bzl", "pub")
   pub.from_lock(
       name = "pub_deps",
       lock = "//app:pubspec.lock",
   )
   use_repo(pub, "pub_deps")
   ```

Write the lock before you add these lines by hand. Without it, Bazel stops with
an error.

To add another package and refresh the lock:

```sh
dx add --apply pub_deps:http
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
another one.

## Packaging

### Apps

`dx generate` writes the targets of a Flutter package from its
`pubspec.yaml`. For a package named `shop` with a `lib/main.dart`, it writes:

```python
load("@rules_dx//flutter:defs.bzl", "flutter_app", "flutter_library", "flutter_web_app")

flutter_library(
    name = "shop",
    srcs = ["lib/home.dart", "lib/main.dart"],
    assets = ["images/logo.png"],
    package = ":pubspec-metadata",
    visibility = ["//visibility:public"],
    deps = ["@pub_deps//:flutter"],
)

flutter_app(
    name = "shop_app",
    main = "lib/main.dart",
    package = ":pubspec-metadata",
    deps = [":shop", "@pub_deps//:flutter"],
)

flutter_web_app(
    name = "shop_web",
    app = ":shop_app",
)
```

- It writes `flutter_web_app` when the package has a `web/index.html`.
- `assets`, `shaders` and `fonts` hold the files that the `flutter:` section
  of `pubspec.yaml` names. A font with a weight or style gets a
  `flutter_font`. With `uses-material-design: true`, the library also depends
  on `@rules_dx//flutter:material_icons`.
- The app depends on the library when `lib/main.dart` imports another file of
  the package, or when the library has assets, shaders or fonts. Otherwise
  the app depends on `material_icons` itself.
- It tells you about an asset that is missing, and about one with `flavors`,
  which you add by hand.
- An app, a font family or a `glob()` that you wrote stays as you wrote it.

Add the Android and iOS apps by hand, because they need the id of your app:

```python
load("@rules_dx//flutter:defs.bzl", "flutter_android_app")

flutter_android_app(
    name = "apk",
    app = ":shop_app",
    app_id = "com.example.shop",
)
```

What each app target builds:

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

To build a `flutter_app` in profile mode, write a transition that
sets `@rules_dx//flutter:profile` to `True` and `//command_line_option:compilation_mode`
to `opt`, and apply it to the app's label attribute.

## Toolchain

rules_dx registers the Flutter toolchains, so you need no setup to use the
pinned SDK.

Flutter has no Windows arm64 SDK. On Windows arm64 you get the x64 SDK, which
Windows runs emulated. A Windows desktop app built with it is an x64 app, not
arm64.

To pick another version, add this to `MODULE.bazel`:

```python
flutter = use_extension("@rules_dx//flutter:extensions.bzl", "flutter")
flutter.toolchain(flutter_version = "3.50.2")
```

You can declare more SDKs beside it. Give each one a `name`:

| Tag                        | Declares                                                         |
| -------------------------- | ---------------------------------------------------------------- |
| `flutter.toolchain`        | A release with checksums that rules_dx knows                     |
| `flutter.custom_framework` | A framework from another repository, with a release's engine     |
| `flutter.custom_engine`    | An engine from another repository, with a release's framework    |
| `flutter.custom_sdk`       | A framework and an engine that both come from other repositories |
| `flutter.checkout`         | A flutter/flutter checkout and the engine you built in it        |

Builds use the SDK named `flutter`. To use another one for every build, name it
with `flutter.use_sdk`:

```python
flutter.toolchain(name = "next", flutter_version = "3.50.2")
flutter.use_sdk(name = "next")
```

To use it for one build, pass `--@rules_dx//flutter:sdk=next`. If you name an
SDK that you did not declare, the build fails and lists the names you can use.

### Your own Flutter checkout

To build with the framework of your flutter/flutter checkout and the engine of a
release, add this to `MODULE.bazel`:

```python
bazel_dep(name = "rules_flutter", version = "0.4.1")

local_framework = use_repo_rule("@rules_flutter//flutter:local_sdk.bzl", "flutter_local_framework")

local_framework(name = "my_framework")

flutter = use_extension("@rules_dx//flutter:extensions.bzl", "flutter")
flutter.custom_framework(
    name = "mine",
    flutter_version = "3.50.2",
    framework = "@my_framework",
)
flutter.use_sdk(name = "mine")
```

Then put the path of your checkout in `user.bazelrc`:

```text
common --repo_env=FLUTTER_CHECKOUT=/home/me/flutter
```

The next build uses your edits to the framework.

If you also built the engine in the checkout, you need only the path and these
lines:

```python
flutter = use_extension("@rules_dx//flutter:extensions.bzl", "flutter")
flutter.checkout(name = "local")
flutter.use_sdk(name = "local")
```

For `flutter.custom_engine` and `flutter.custom_sdk`, see
[Replacing one half](https://github.com/aran/rules_flutter#replacing-one-half)
in the rules_flutter README.
