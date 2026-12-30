# Android

Build Android apps with rules_dx, with a pinned SDK that Bazel downloads for you.
The [Android page](https://devhusdk.github.io/rules_dx/docs/languages/android.html) shows setup, every rule and the tools dx runs.

## Setup

Accept the Android SDK license in your root `MODULE.bazel`:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["android-sdk-license"])
```

That is all you need: no `ANDROID_HOME` and no `register_toolchains`. If
`dx init --apply` did not set up your repo, also add these lines to `.bazelrc`:

```text
build --tool_java_runtime_version=remotejdk_25
build --tool_java_language_version=17
```

To change the defaults, add one `android.toolchain` tag to your root module:

```python
android = use_extension("@rules_dx//android:extensions.bzl", "android")
android.toolchain(
    api_level = 33,
    extra_packages = ["platform-tools"],
)
```

- `api_level`: the SDK platform, 31 to 34. The default is 34.
- `extra_packages`: `platform-tools` gives [`dx run`](#run-on-a-device) a pinned
  adb. `emulator` lets it start an emulator (350 to 490 MB, without a system
  image).
- `mirror`: an `https` base URL to download the packages from.
- `enabled`: `False` turns the SDK downloads off.
- `use_android_home`: `True` builds with your own SDK.

With `use_android_home`, the SDK in `ANDROID_HOME` needs `platform-tools`,
build-tools 35.0.0 or newer and the platform of your `api_level`, which can then
be any level you installed. The NDK is still downloaded.

For your own rules, `use_repo(android, "dx_android_sdk")` gives you `ndk`,
`zipalign`, `apksigner_jar`, `bundletool_jar`, `android_jar`, `adb` and
`emulator`. `adb` and `emulator` are empty until you list their package.

Builds run on Linux x86_64, Linux arm64, macOS arm64, Windows x86_64 and Windows
arm64. There is no emulator for Linux arm64 or Windows arm64.

On Linux arm64, Google ships no Android tools. rules_dx uses its own `aapt2` and
`zipalign` and compiles native code with LLVM. `adb`, `aidl`, `aapt` and
`dexdump` do not run there, and neither does a Flutter Android app.

`rules_android` resolves its own Maven dependencies from the
`rules_android_maven` install. To lock or change them, add your own
`maven.install(name = "rules_android_maven", lock_file = ...)` to your root
`MODULE.bazel`.

## Packaging

### Application packaging

`android_apk` builds one installable APK:

```python
load("@rules_dx//android:defs.bzl", "android_apk")

android_apk(
    name = "app_apk",
    app_id = "com.example.app",
    deps = [":app_jni"],
    permissions = ["android.permission.INTERNET"],
    resource_files = glob(["res/**"]),
    assets = glob(["assets/**"]),
    assets_dir = "assets",
)
```

`:app_apk` is signed with the debug key. Builds never use a release key.

- `platforms`: `android_arm64` and `android_x86_64`, both by default. Do not use
  `select()`.
- `deps`: your native libraries. Set `alwayslink = True` so
  `ANativeActivity_onCreate` stays exported, and add `-landroid -llog` to the
  link options if you use the NDK APIs.
- `manifest`: without one you get a `NativeActivity` that loads your library. A
  custom `NativeActivity` manifest must set `android.app.lib_name` to
  `<name>_bin`.
- Java `srcs` plus your own `manifest` give you a Java bridge. Call
  `System.loadLibrary("<name>_bin")`.
- `min_os`: the lowest API level, such as `{"android": "24"}`. The default is 31
  and the minimum is 21. Your own `manifest` must declare the same
  `minSdkVersion`.
- `app_id`: the application ID.
- `activity`, `permissions`, `version_code`, `version_name`: go into the
  generated manifest. With your own `manifest`, write them there instead.

`dx test` also runs `:app_apk_check_test`, which checks that the APK and App
Bundle are readable, unsigned and complete. It exits `0` when they are good, `1`
when it rejects one and `2` when a file is missing.

The unsigned APK is `:app_apk_unsigned_file` and the App Bundle is
`:app_apk_aab_file`. See [Release signing](#release-signing) and
[App Bundles](#app-bundles).

### Java and Kotlin libraries

Set `platforms = ["android"]` on a `java_library` or `kotlin_library` to compile
it against the Android SDK. `dx generate` does this for sources that import
`android.*`. `android_resources` turns a manifest and resources into the `R`
class:

```python
load("@rules_dx//android:defs.bzl", "android_apk", "android_resources")
load("@rules_dx//java:defs.bzl", "java_library")

android_resources(
    name = "resources",
    custom_package = "com.example.app",
    manifest = "AndroidManifest.xml",
    resource_files = glob(["res/**"]),
)

java_library(
    name = "app",
    srcs = ["src/main/java/com/example/app/App.java"],
    platforms = ["android"],
    deps = [":resources"],
)

android_apk(
    name = "app_apk",
    activity = "com.example.app.App",
    app_id = "com.example.app",
    deps = [
        ":app",
        ":resources",
    ],
)
```

List the resources in the APK's `deps` too. Libraries do not pass them on.

### Run on a device

```sh
dx run //path:app_apk
dx run //path:app_apk -- --device emulator-5554
```

dx installs the app and opens it on the connected device, or starts your emulator
if there is none. With several, pick one with `--device`, giving an `adb devices`
serial or an emulator name. Builds and tests never touch a device.

- `--log` follows the app's log until you press Ctrl-C.
- `--dump-log` prints the device log so far and exits.
- `--activity` opens a different activity.
- `--no-install` opens the copy already on the device.
- `--no-open` installs without opening.

`dx run` needs adb: list `platform-tools` in `extra_packages`, or set
`ANDROID_HOME`. `ADB` and `EMULATOR` point dx at a specific program. See
[Run a phone app](../docs/cli/commands/run.md#run-a-phone-app) for exit codes.

### Release signing

Sign the unsigned APK with a launcher that runs only when you ask:

```python
load("@rules_dx//android:defs.bzl", "android_sign")

android_sign(name = "sign", package = ":app_apk_unsigned_file")
```

Pass the key through the environment, never through BUILD files:

```sh
export DX_SIGN_KEYSTORE=release.jks DX_SIGN_STORE_PASS_FILE=store.pass
export DX_SIGN_KEY_ALIAS=release DX_SIGN_KEY_PASS_FILE=key.pass DX_SIGN_OUT=app-release.apk
bazel run //path:sign
```

`DX_SIGN_KEY_ALIAS` and `DX_SIGN_KEY_PASS_FILE` are optional. Relative paths
start from the directory you run from. The package must have no signature yet.

`android_sign` also takes:

- `schemes`: any of `v1`, `v2`, `v3`, `v4`. The default is the first three. `v4`
  needs `v2` or `v3` and writes `<DX_SIGN_OUT>.idsig` next to the APK.
- `min_sdk`: the signing minimum SDK, from the manifest by default and at least 21.
- `testonly`: set it to sign a testonly package.

Exit codes: `0` signed, `1` wrong password or alias, or a bad package, `2`
missing file or variable, or `DX_SIGN_OUT` is the input, `127` no build-tools or
Java runtime.

### App Bundles

`android_apk` also builds `:<name>_aab_file`, the unsigned App Bundle
`<name>_bundle_unsigned.aab` of the same app.

#### APK sets

Turn a bundle into the split APKs one device installs:

```python
load("@rules_dx//android:defs.bzl", "android_apk_set")

android_apk_set(name = "app_set", aab = ":app_apk_aab_file", device_spec = "device.json")
```

`device_spec` is a bundletool device spec. Save one from a connected device with
`bundletool get-device-spec --output=device.json`, or write it by hand:

```json
{
  "supportedAbis": ["x86_64"],
  "supportedLocales": ["en"],
  "screenDensity": 420,
  "sdkVersion": 34
}
```

The APKs are signed with the debug key, for development only. You get the
directory `<name>_apks`, and the `apks` output group holds the `.apks` archive.
`dx run //path:app_set` installs the set and opens the app, with the same
[flags](#run-on-a-device) as an APK.

A bundle that does not match the spec fails with
`dx-android-apk-set: device spec ... does not match ...` and exit 1. A missing
bundle or spec exits 2.

#### Upload signing

Sign a bundle with your upload key:

```python
load("@rules_dx//android:defs.bzl", "android_sign")

android_sign(name = "sign_aab", package = ":app_apk_aab_file")
```

```sh
export DX_SIGN_KEYSTORE=upload.jks DX_SIGN_STORE_PASS_FILE=store.pass
export DX_SIGN_KEY_ALIAS=upload DX_SIGN_KEY_PASS_FILE=key.pass DX_SIGN_OUT=app-release.aab
bazel run //path:sign_aab
```

The variables are the same as for APKs, but `DX_SIGN_KEY_ALIAS` is required. The
key must be RSA or EC and its certificate currently valid. A self-signed one is
fine.

Exit codes: `0` signed, `1` wrong password or alias, or an already signed or
invalid bundle, `2` missing file or variable, or `DX_SIGN_OUT` is the input,
`127` no bundletool or `jarsigner`.

### Example

[`tests/fixtures/adopt_android`](tests/fixtures/adopt_android/README.md) builds
an APK from Rust, C++ and Java sources.

## Native libraries

Set `platforms` on a [language rule](../platforms/README.md) to build it for
Android. `cc_binary` with `linkshared` links Rust and C into one shared library:

```python
load("@rules_dx//cc:defs.bzl", "cc_binary", "cc_library")
load("@rules_dx//rust:defs.bzl", "rust_static_library")

cc_library(
    name = "native",
    srcs = ["native.c"],
    hdrs = ["native.h"],
)

rust_static_library(
    name = "core",
    srcs = ["src/lib.rs"],
    alwayslink = True,
    deps = [":native"],
)

cc_binary(
    name = "core_arm64",
    linkshared = True,
    platforms = ["android_arm64"],
    deps = [":core"],
)
```

`alwayslink` keeps the `#[unsafe(no_mangle)]` functions of `:core` exported. For an APK
you don't need the `cc_binary`: put `:core` in the `deps` of `android_apk`.

## Work on these rules

From a rules_dx checkout:

```sh
dx test //android/...
```

To run the fixture app on an emulator at `emulator-5554`, run
`android/tests/fixtures/rust_apk/device_run.sh emulator-5554 <dir>` from the
repository root, with `adb` and `jq` on `PATH`. Logs go to `<dir>`.
