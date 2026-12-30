# Flutter

Build, run and test Flutter apps with rules_dx.
The [Flutter page](https://devhusdk.github.io/rules_dx/docs/languages/flutter.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Setup

You need no Flutter, Dart or Android SDK on your machine:

```sh
dx init --apply demo-app
```

[`tests/consumer`](https://github.com/devhusdk/rules_dx/blob/main/flutter/tests/consumer) is a minimal project.
To use another Flutter version, see [Toolchain](#toolchain).

### Pub packages

List the packages in your app's `pubspec.yaml`, then:

1. Write `pubspec.lock` with the pinned SDK. Run this again whenever you change
   packages by hand:

   ```sh
   bazel run @rules_dx//flutter:pub -- get --directory app
   ```

2. Run `dx generate --apply`. It adds your imports to `deps` and this hub (a
   Bazel repository with one target per locked package) to `MODULE.bazel`:

   ```python
   pub = use_extension("@rules_dx//flutter:extensions.bzl", "pub")
   pub.from_lock(
       name = "pub_deps",
       lock = "//app:pubspec.lock",
   )
   use_repo(pub, "pub_deps")
   ```

Or add one package and refresh the lock:

```sh
dx add --apply pub_deps:http
```

## Quality

The [Dart](../dart/README.md#quality) tools check your Flutter sources.

### Run or turn off one check

`dx lint //app:greet` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## API docs

`dx docs` runs `dart doc` on every `flutter_library` with a `lib/` source. For
one, `bazel build //path:name.docs`. Set `docs_package` to change the package
name.

## Packaging

### Apps

`dx generate` writes the targets from your `pubspec.yaml`. For a package `shop`
with a `lib/main.dart`:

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

`flutter_web_app` appears when there is a `web/index.html`. `assets`, `shaders`
and `fonts` come from the `flutter:` section of `pubspec.yaml`. Add assets with
`flavors` by hand. Targets and `glob()`s you wrote stay as they are.

Add Android and iOS apps by hand, because they need your app id. Android also
needs the SDK license accepted in `MODULE.bazel`:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["android-sdk-license"])
```

Then add the app to your `BUILD.bazel`:

```python
load("@rules_dx//flutter:defs.bzl", "flutter_android_app")

flutter_android_app(
    name = "apk",
    app = ":shop_app",
    app_id = "com.example.shop",
)
```

- `flutter_android_app` needs no Gradle and uses the SDK rules_dx downloads.
  `platforms` can be `android_arm64` (default), `android_x86_64` or both.
- `flutter_ios_app` builds only on macOS. It is always a Flutter debug build; use
  `-c dbg` to debug native code or attach `flutter_bazel`.

```sh
dx run //app:apk
dx run //app:ios_app -- --device "iPhone 16"
```

See [Run a phone app](../docs/cli/commands/run.md#run-a-phone-app) for flags.

`apk` also declares `:apk_unsigned_file` for
[`android_sign`](../android/README.md#release-signing) and `:apk_check_test`,
which `dx test` runs.

### Profile builds

To build in profile mode, write a transition that sets
`@rules_dx//flutter:profile` to `True` and `//command_line_option:compilation_mode`
to `opt`, and apply it to the app's label attribute.

## Toolchain

You need no setup to use the pinned SDK. Flutter has no Windows arm64 SDK, so
there you get the x64 one, emulated, and desktop apps are x64.

To pick another version:

```python
flutter = use_extension("@rules_dx//flutter:extensions.bzl", "flutter")
flutter.toolchain(flutter_version = "3.50.2")
```

You can declare more SDKs, each with a `name`:

| Tag                        | Declares                                                         |
| -------------------------- | ---------------------------------------------------------------- |
| `flutter.toolchain`        | A release with checksums that rules_dx knows                     |
| `flutter.custom_framework` | A framework from another repository, with a release's engine     |
| `flutter.custom_engine`    | An engine from another repository, with a release's framework    |
| `flutter.custom_sdk`       | A framework and an engine that both come from other repositories |
| `flutter.checkout`         | A flutter/flutter checkout and the engine you built in it        |

Builds use the SDK named `flutter`. Choose another with `flutter.use_sdk` for
every build, or `--@rules_dx//flutter:sdk=next` for one:

```python
flutter.toolchain(name = "next", flutter_version = "3.50.2")
flutter.use_sdk(name = "next")
```

### Your own Flutter checkout

To build with your checkout's framework and a release engine:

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

Then point to it in `user.bazelrc`:

```text
common --repo_env=FLUTTER_CHECKOUT=/home/me/flutter
```

If you built the engine there too, set the path and add:

```python
flutter = use_extension("@rules_dx//flutter:extensions.bzl", "flutter")
flutter.checkout(name = "local")
flutter.use_sdk(name = "local")
```

For `custom_engine` and `custom_sdk`, see
[Replacing one half](https://github.com/aran/rules_flutter#replacing-one-half).
