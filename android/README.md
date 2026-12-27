# Android

This directory helps you fetch a pinned Android SDK and build Android apps with rules_dx.
The [Android page](https://devhusdk.github.io/rules_dx/docs/languages/android.html) shows setup, every rule and the tools dx runs.

## Setup

Add this to your root `MODULE.bazel`. It accepts the Android SDK license:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["android-sdk-license"])
```

Only the root module's `dx_licenses.accept` tags count. A tag in a dependency's
`MODULE.bazel` is ignored.

You need no `ANDROID_HOME` and no `register_toolchains` line. Bazel
downloads the NDK, build-tools, platform and platform-tools for your
machine only when a build needs them.

If `dx init --apply` did not set up your repo, add these lines to its
`.bazelrc`:

```text
build --tool_java_runtime_version=remotejdk_25
build --tool_java_language_version=17
```

To change the defaults, add one `android.toolchain` tag:

```python
android = use_extension("@rules_dx//android:extensions.bzl", "android")
android.toolchain(
    api_level = 33,
    extra_packages = ["platform-tools"],
)
```

- `api_level`: the SDK platform, 31 to 34. The default is 34.
- `extra_packages`: `platform-tools` gives the
  [device launchers](#run-on-a-device) a pinned adb. `emulator` adds the
  emulator, a download of 350 to 490 MB without a system image.
- `mirror`: an `https` base URL to download the packages from.
- `enabled`: `False` turns the SDK downloads off.

The `dx_android_sdk` repository has the targets `ndk`, `zipalign`,
`apksigner_jar`, `bundletool_jar`, `android_jar`, `adb` and `emulator` for
your own rules. Name it in `use_repo(android, "dx_android_sdk")` to use them.
`adb` and `emulator` are empty until you list their package. `ndk` is the
`source.properties` file of the NDK. The unpacked NDK holds what C and C++
builds for arm64 and x86_64 read, without `ndk-build`, `simpleperf` and the
other tools.

Only the one tag in your root module counts. Without one, the defaults apply,
plus the `extra_packages` your dependencies ask for.

Builds run on Linux x86_64, macOS arm64, Windows x86_64 and Windows arm64.
Google ships no SDK for Linux arm64, so Bazel skips the Android targets
there, and no emulator for Windows arm64.

To build with the SDK in `ANDROID_HOME` instead, declare it as a toolchain
in your root `BUILD.bazel`. It needs build-tools 35.0.0 or newer:

```python
toolchain(
    name = "android_sdk",
    toolchain = "@androidsdk//:sdk",
    toolchain_type = "@rules_android//toolchains/android_sdk:toolchain_type",
)
```

Then register it in your root `MODULE.bazel`:

```python
bazel_dep(name = "rules_android", version = "0.8.2")

android_sdk_repository = use_extension("@rules_dx//android:extensions.bzl", "android_sdk_repository")
use_repo(android_sdk_repository, "androidsdk")

register_toolchains("//:android_sdk")
```

`rules_android` resolves its Maven dependencies from the
`rules_android_maven` install. The lock, raised versions and exclusions in
rules_dx apply only inside rules_dx. In your project, the first fetch resolves
the versions that `rules_android` declares through Coursier.

To lock them, add your own
`maven.install(name = "rules_android_maven", lock_file = ...)` to your root
`MODULE.bazel`. Its `artifacts` can raise a version, and its
`excluded_artifacts` can drop a package.

## Packaging

### Application packaging

`android_apk` from `@rules_dx//android:defs.bzl` builds one installable APK
from static native deps with `rules_android`:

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

Build `:app_apk` for the installable `app_apk.apk`. The package links one
`lib/<abi>/lib<name>_bin.so` per ABI from the static native deps and signs
the APK with the debug key. Builds never use a release key.

- `platforms`: the ABIs to build. The default is `android_arm64` and
  `android_x86_64`, the only two supported. Do not set it with
  `select()`.
- `deps`: the native deps. They need `alwayslink = True` so
  `ANativeActivity_onCreate` stays exported, and `-landroid -llog` as
  link options when they use the NDK APIs.
- `manifest`: unset gives a manifest that launches a `NativeActivity`
  loading that library. A custom `NativeActivity` manifest must set
  `android.app.lib_name` to `<name>_bin`.
- Java `srcs` with a `manifest` that names your own activity package a
  Java bridge. Load the library with `System.loadLibrary("<name>_bin")`.
- `min_os`: the lowest Android API level the app runs on, such as
  `{"android": "33"}`. The generated manifest and the native libraries use
  it. The default is 31, the lowest supported. Your own `manifest` must
  declare the same `minSdkVersion`.
- `app_id`: the application ID of the APK and the App Bundle, also with your
  own `manifest`.
- `activity`, `permissions`, `version_code` and `version_name`: go into the
  generated manifest. With your own `manifest`, write them there: setting
  them on `android_apk` is an error.

Analysis, the step where Bazel reads BUILD files before it runs
anything, fails on unknown ABIs, an empty ABI set, a malformed app ID, a
`min_os` below 31, a non-positive version code, an empty launch
activity, a setting your own `manifest` would drop, or an adb launcher without a serial.

The unsigned package is `:app_apk_unsigned_file` and the App Bundle is
`:app_apk_aab_file`. See [Release signing](#release-signing) and
[App Bundles](#app-bundles).

### Java and Kotlin libraries

Set `platforms = ["android"]` on a `java_library` or `kotlin_library` to
compile it against the Android SDK. `dx generate` sets it for sources that
import `android.*`. `android_resources` turns a manifest and resource files
into the `R` class:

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
    srcs = ["App.java"],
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

List the resources in `deps` of the APK too: a Java or Kotlin library does
not pass them on.

### Run on a device

Device operations are launchers: targets that do their work only when
you `bazel run` them, never at build time:

```python
load("@rules_dx//android:defs.bzl", "android_adb_install", "android_adb_log", "android_adb_start")

android_adb_install(name = "install", apk = ":app_apk_file", serial = "emulator-5554")
android_adb_start(name = "start", app_id = "com.example.app", serial = "emulator-5554")
android_adb_log(name = "log", serial = "emulator-5554")
```

```sh
bazel run //path:install
bazel run //path:start
bazel run //path:log
```

- `serial` names the device or emulator.
- `android_adb_install` takes exactly one of `apk` or `apk_set`. `apk_set`
  names an [`android_apk_set`](#apk-sets).
- `android_adb_start` starts `android.app.NativeActivity`. Set `activity`
  to start your own.
- `android_adb_log` prints the device log so far and stops.

The launchers run the pinned adb when `extra_packages` lists
`platform-tools`. Set `ADB` to the path of another adb to use that one
instead. They exit `127` without an adb, and with adb's own code otherwise.

### Release signing

`:app_apk_unsigned_file` is the unsigned package. Sign it with a
launcher that runs only when you ask:

```python
load("@rules_dx//android:defs.bzl", "android_check", "android_sign")

android_sign(name = "sign", package = ":app_apk_unsigned_file")
android_check(name = "sign_check", package = ":app_apk_unsigned_file")
```

`bazel test :sign_check` checks the package without signing it. The
package must be a readable zip with an `AndroidManifest.xml` and no
signature yet.

`android_sign` takes:

- `schemes`: any of `v1`, `v2`, `v3` and `v4`. Default `v1`, `v2`, `v3`.
- `min_sdk`: the signing minimum SDK. Default the manifest value, at
  least 31.
- `testonly`: set it to sign a testonly package.

Unknown or duplicate schemes, `v4` without `v2` or `v3`, and a low
`min_sdk` fail at analysis. A run with `v4` also writes the signature
next to the APK as `<DX_SIGN_OUT>.idsig`. A run without `v4` deletes a
stale one.

Pass the key through the environment of the run, never through BUILD
files:

```sh
export DX_SIGN_KEYSTORE=release.jks DX_SIGN_STORE_PASS_FILE=store.pass
export DX_SIGN_KEY_ALIAS=release DX_SIGN_KEY_PASS_FILE=key.pass DX_SIGN_OUT=app-release.apk
bazel run //path:sign
```

Passwords are read from the named files only. `DX_SIGN_KEY_ALIAS` and
`DX_SIGN_KEY_PASS_FILE` are optional. Relative paths resolve against
the directory you ran from.

The launcher aligns the APK with the pinned build-tools `zipalign` and
signs it with `apksigner`. It verifies the result and only then writes
`DX_SIGN_OUT`. `apksigner` runs on the Java runtime that
`--tool_java_runtime_version` picks. Neither `ANDROID_HOME` nor `PATH`
supplies a tool.

Exit codes:

- `0`: the signed APK is written.
- `1`: a wrong password, wrong alias or malformed package. No APK is
  written.
- `2`: a missing file or variable, or `DX_SIGN_OUT` names the input.
- `127`: no build-tools or no Java runtime.

### App Bundles

`android_apk` also declares `:<name>_aab_file`. It builds the
unsigned App Bundle `<name>_bundle_unsigned.aab` from the same app as the
APK. The bundle keeps the APK's app ID, version, API floor, ABIs,
resources, assets and native library. For the example above,
`:app_apk_aab_file` builds `app_apk_bundle_unsigned.aab`.

Check an App Bundle with a test:

```python
load("@rules_dx//android:defs.bzl", "android_check")

android_check(
    name = "aab_check",
    package = ":app_apk_aab_file",
    platforms = ["android_arm64", "android_x86_64"],
    resources = ["string/app_name"],
)
```

| Attribute                    | Default               | Meaning                                                                  |
| ---------------------------- | --------------------- | ------------------------------------------------------------------------ |
| `package`                    | required              | The `.apk` or `.aab` to check.                                           |
| `platforms`                  | `[]`                  | Platforms whose ABI must ship a `base/lib/<abi>/*.so`. App Bundles only. |
| `resources`                  | `[]`                  | `type/name` resources the bundle must resolve. App Bundles only.         |
| `size`, `tags`, `visibility` | `"small"`, none, none | Passed to the test.                                                      |

For a bundle, the test runs `bundletool validate`, reads the base module
manifest, checks each ABI entry, and resolves each resource with
`bundletool dump resources`. For an APK, it checks that the package is
readable, has a manifest, and carries no signature.

The test exits:

- `0` for a good package;
- `1` when the package is rejected;
- `2` when the package or bundletool is missing.

Unknown ABIs, resources that are not `type/name`, and `platforms` or
`resources` on an APK fail at analysis.

#### APK sets

Turn a bundle into the split APKs one device installs:

```python
load("@rules_dx//android:defs.bzl", "android_adb_install", "android_apk_set")

android_apk_set(name = "app_set", aab = ":app_apk_aab_file", device_spec = "device.json")
android_adb_install(name = "install_set", apk_set = ":app_set", serial = "emulator-5554")
```

`device_spec` is a bundletool device spec JSON. Write one by hand or
save the spec of a connected device with
`bundletool get-device-spec --output=device.json`:

```json
{
  "supportedAbis": ["x86_64"],
  "supportedLocales": ["en"],
  "screenDensity": 420,
  "sdkVersion": 34
}
```

The rule runs `bundletool build-apks` and `extract-apks` with the
rules_android debug key, so the APKs are for development only. Its
default output is the directory `<name>_apks` of APKs. The `apks` output
group holds the `.apks` archive.

bundletool runs the `aapt2` of your Android SDK toolchain. Bazel skips the
rule on Linux arm64, which has no Android SDK.

- A bundle that does not match the spec fails the build with
  `dx-android-apk-set: device spec ... does not match ...` and exit 1.
- A missing bundle or spec exits 2.
- An `aab` without one `.aab` or a `device_spec` without one `.json`
  fails at analysis.

`bazel run //path:install_set` installs the set with
`adb install-multiple -r`.

#### Upload signing

Sign a bundle with your upload key through a launcher:

```python
load("@rules_dx//android:defs.bzl", "android_sign")

android_sign(name = "sign_aab", package = ":app_apk_aab_file")
```

Pass the key through the environment of the run:

```sh
export DX_SIGN_KEYSTORE=upload.jks DX_SIGN_STORE_PASS_FILE=store.pass
export DX_SIGN_KEY_ALIAS=upload DX_SIGN_KEY_PASS_FILE=key.pass DX_SIGN_OUT=app-release.aab
bazel run //path:sign_aab
```

The variables match APK signing, except that `DX_SIGN_KEY_ALIAS` is
required. `DX_SIGN_KEY_PASS_FILE` is optional. Passwords are read from
the named files only, and relative paths resolve against the directory
you ran from.

App Bundles carry a JAR signature, so the launcher uses `jarsigner`
and `keytool` from the JDK that `--tool_java_runtime_version` picks. It:

1. rejects a bundle that is already signed;
2. runs `bundletool validate`;
3. signs with `SHA256withRSA` or `SHA256withECDSA` and a SHA-256 digest;
4. verifies the result with `jarsigner -verify -strict`;
5. only then writes `DX_SIGN_OUT`.

The upload key must be RSA or EC. Upload keys are self-signed, so the
self-signed warning passes. An expired or not yet valid certificate
fails.

Exit codes:

- `0`: the signed bundle is written.
- `1`: a wrong password, wrong alias, or an already-signed or invalid
  bundle. No bundle is written.
- `2`: a missing file or variable, or `DX_SIGN_OUT` names the input.
- `127`: no bundletool or no `jarsigner`.

### Example

[`tests/fixtures/adopt_android`](tests/fixtures/adopt_android/README.md)
builds an APK from Rust, C++ and Java sources.

## Native libraries

Set `platforms` on a [language rule](../platforms/README.md) to build it for
Android. `cc_binary` with `linkshared` links Rust and C into one shared
library:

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

`:core_arm64` is one `.so` for `android_arm64`. `alwayslink` keeps the
`#[no_mangle]` functions of `:core` exported. Declare a second target with
`android_x86_64` for the emulator. An APK needs neither: `android_apk` takes
`:core` in `deps` and builds it for each of its own `platforms`.

## Work on these rules

From a rules_dx checkout, run the tests with:

```sh
dx test //android/...
```

To run the fixture app on an emulator at `emulator-5554`, run
`android/tests/fixtures/rust_apk/device_run.sh emulator-5554 <dir>` from the
repository root, with `adb` and `jq` on `PATH`. It writes its logs to
`<dir>`.
