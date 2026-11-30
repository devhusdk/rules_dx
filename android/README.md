# Android

This directory helps you fetch a pinned Android SDK and build Android apps with rules_dx.

Load its rules in a `BUILD.bazel` file, the file that declares what Bazel
builds, from `@rules_dx//android:defs.bzl`.
`extensions.bzl` holds the module extension: the part you call from
`MODULE.bazel` to set up toolchains and dependencies.
The tests live in `tests/`. The [Android page](../docs/languages/android.md) shows
setup, every rule and the tools dx runs.

Run the Android tests from a rules_dx checkout:

```sh
tools/dx test //android/...
```

## Packaging

### Application packaging

`android_rust_apk` from `@rules_dx//android:defs.bzl` builds one installable
APK from static native deps with `rules_android`:

```python
load("@rules_dx//android:defs.bzl", "android_rust_apk")

android_rust_apk(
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

- `platforms`: the ABIs to build, as platform labels. The default is
  `@rules_dx//android:arm64-v8a` and `@rules_dx//android:x86_64`. Any
  other label fails. rules_dx sets up the NDK and Rust toolchains for these
  two 64-bit ABIs only, so it builds no `armeabi-v7a` or `x86` code. Do not
  set it with `select()`.
- `deps`: the native deps. They need `alwayslink = True` so
  `ANativeActivity_onCreate` stays exported, and `-landroid -llog` as
  link options when they use the NDK APIs.
- `manifest`: unset gives a manifest that launches a `NativeActivity`
  loading that library. A custom `NativeActivity` manifest must set
  `android.app.lib_name` to `<name>_bin`.
- Java `srcs` with a `manifest` that names your own activity package a
  Java bridge. Load the library with `System.loadLibrary("<name>_bin")`.
- `app_id`, `permissions`, `api_level`, `version_code`, and
  `version_name`: you set these.

Analysis, the step where Bazel reads BUILD files before it runs
anything, fails on unknown ABIs, an empty ABI set, a malformed app ID, a
downgraded API level, a non-positive version code, an empty launch
activity, or an adb launcher without a serial.

Package outputs build only when you name their label. For the `.aab`
output, see [App Bundles](#app-bundles).

`android_java_library` and `android_kotlin_library` from
`@rules_dx//android:defs.bzl` are rules_android `android_library` and
rules_kotlin `kt_android_library`. `dx generate` writes them for Java and
Kotlin sources that import the Android SDK.

Device operations are launchers: targets that do their work only when
you `bazel run` them, never at build time:

```python
load("@rules_dx//android:defs.bzl", "android_adb_install", "android_adb_log", "android_adb_start")

android_adb_install(name = "install", apk = ":app_apk_file", serial = "emulator-5554")
android_adb_start(name = "start", app_id = "com.example.app", serial = "emulator-5554")
android_adb_log(name = "log", serial = "emulator-5554")
```

Run one with `bazel run //path:install`. `serial` names the device or
emulator. The launcher runs the pinned adb when `extra_packages` of the
`android` extension lists `platform-tools`. Set `ADB` to the path of
another adb to use that one instead.

`android_adb_install` takes exactly one of `apk` or `apk_set`. Neither or
both fail at analysis. `apk_set` names an [`android_apk_set`](#apk-sets)
and installs its split APKs with `adb install-multiple -r`.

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

Unknown or duplicate schemes, `v4` without `v2` or `v3`, and a low
`min_sdk` fail at analysis. A run with `v4` also writes the signature
next to the APK as `<DX_SIGN_OUT>.idsig`. A run without `v4` deletes a
stale one.

Pass the key through the environment of the run, never through BUILD
files:

```sh
export DX_SIGN_KEYSTORE=release.jks DX_SIGN_STORE_PASS_FILE=store.pass
export DX_SIGN_KEY_ALIAS=release DX_SIGN_KEY_PASS_FILE=key.pass DX_SIGN_OUT=app-release.apk
bazel run //path:sign --java_runtime_version=remotejdk_25
```

Passwords are read from the named files only. `DX_SIGN_KEY_ALIAS` and
`DX_SIGN_KEY_PASS_FILE` are optional. Relative paths resolve against
the directory you ran from.

The launcher aligns the APK with the pinned build-tools `zipalign` and
signs it with `apksigner`. It verifies the result and only then writes
`DX_SIGN_OUT`. `apksigner` runs on the Java runtime that
`--java_runtime_version` picks. Set it, for example to `remotejdk_25`;
the default `local_jdk` is the host JDK. Neither `ANDROID_HOME` nor
`PATH` supplies a tool. `apksigner` turns on the schemes the minimum SDK
needs, so an API 31 package carries a v3 signature.

Exit codes:

- `0`: the signed APK is written.
- `1`: a wrong password, wrong alias or malformed package. No APK is
  written.
- `2`: a missing input.
- `127`: missing build-tools (no `configure` tag) or no Java runtime.

Run `bazel test //android/tests/fixtures/rust_apk:sign_test` to sign a
package with a generated test key and verify it.

### App Bundles

`android_rust_apk` also declares `:<name>_aab_file`. It builds the
unsigned App Bundle `<name>_bundle_unsigned.aab` from the same app as the
APK. The bundle keeps the APK's app ID, version, API floor, ABIs,
resources, assets and native library. For the example above,
`:app_apk_aab_file` builds `app_apk_bundle_unsigned.aab`.

To rotate keys, set `debug_signing_lineage_file`.

Check an App Bundle with a test:

```python
load("@rules_dx//android:defs.bzl", "android_check")

android_check(
    name = "aab_check",
    package = ":app_apk_aab_file",
    platforms = ["@rules_dx//android:arm64-v8a", "@rules_dx//android:x86_64"],
    resources = ["string/app_name"],
)
```

| Attribute | Default | Meaning |
| --- | --- | --- |
| `package` | required | The `.apk` or `.aab` to check. |
| `platforms` | `[]` | Platform labels whose ABI must ship a `base/lib/<abi>/*.so`. App Bundles only. |
| `resources` | `[]` | `type/name` resources the bundle must resolve. App Bundles only. |
| `size`, `tags`, `visibility` | `"small"`, none, none | Passed to the test. |

For a bundle, the test runs `bundletool validate`, reads the base module
manifest, checks each ABI entry, and resolves each resource with
`bundletool dump resources`. For an APK, it checks that the package is
readable, has a manifest, and carries no signature.

The test exits:

- `0` for a good package;
- `1` when the package is rejected;
- `2` for a missing package, a missing bundletool, bad arguments, or an
  APK given `--abi` or `--resource`.

Unknown ABIs, resources that are not `type/name`, and `platforms` or
`resources` on an APK fail at analysis.

The check runs the pinned bundletool 1.15.5 on the rules_java JDK. The
`android` extension downloads the jar and checks its checksum.

Build and check the fixture bundles on a Linux x86_64 host:

```sh
bazel build //android/tests/fixtures/rust_apk:app_apk_aab_file \
    --extra_toolchains=@android_ndk_toolchain//:all
bazel test //android/tests/fixtures/rust_apk:check_app_aab_test \
    //android/tests/fixtures/rust_apk:check_aab_missing_abi_test \
    //android/tests/fixtures/rust_apk:check_aab_missing_resource_test \
    //android/tests/fixtures/rust_apk:inspect_aab_test \
    //android/tests/fixtures/rust_apk:inspect_custom_aab_test \
    --test_env=ANDROID_HOME \
    --extra_toolchains=@android_ndk_toolchain//:all
```

The inspect tests read the package, version, SDK floors and library
name from the bundle manifest, and check the asset, the resource table,
the dex and the ELF machine of each `base/lib/<abi>/lib<name>.so`.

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
{"supportedAbis": ["x86_64"], "supportedLocales": ["en"], "screenDensity": 420, "sdkVersion": 34}
```

The rule runs `bundletool build-apks` and `extract-apks` with the
rules_android debug key, so the APKs are for development only. Its
default output is the directory `<name>_apks` of APKs. The `apks` output
group holds the `.apks` archive.

- A bundle that does not match the spec fails the build with
  `dx-android-apk-set: device spec ... does not match ...` and exit 1.
- A missing bundle or spec exits 2.
- An `aab` without one `.aab` or a `device_spec` without one `.json`
  fails at analysis.

`android_adb_install(name, apk_set = ":set")` installs the set with
`adb install-multiple`. Give it exactly one of `apk` or `apk_set`. An
`apk_set` that is not an `android_apk_set` fails at analysis. The set
uses the public debug keystore, so install it for development only.

On a Linux x86_64 host with `emulator-5554` running,
`tools/dx run $pkg:install_set $pkg:start` installs the fixture set and
starts it; `device_run.sh` checks its logcat.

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
bazel run //path:sign_aab --java_runtime_version=remotejdk_25
```

The variables match APK signing, except that `DX_SIGN_KEY_ALIAS` is
required. `DX_SIGN_KEY_PASS_FILE` is optional. Passwords are read from
the named files only, and relative paths resolve against the directory
you ran from.

App Bundles carry a JAR signature, so the launcher uses `jarsigner`
and `keytool` from the selected JDK, not `apksigner`. It:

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
- `2`: missing inputs or variables.
- `127`: a missing bundletool or `jarsigner`.

Run `bazel test //android/tests/fixtures/rust_apk:sign_aab_test` to
sign a generated test bundle with a disposable key and verify it.

### SDK for packaging builds

To start a new app, run `dx init --apply <dir>` and add the sources and
targets above.

Packaging builds read the `androidsdk` repository. It holds the pinned
build-tools, platform and platform-tools packages that the `android`
extension downloads, so you need no `ANDROID_HOME` on Linux x86_64, macOS
arm64, Windows x86_64 or Windows arm64. On Linux arm64 the repository is
empty.

rules_dx pins its own `rules_android_maven` install with a lock file. In
your root `MODULE.bazel`, add your own
`maven.install(name = "rules_android_maven", lock_file = ...)` the same
way, or the first fetch resolves it through Coursier.

Swap in the SDK from your root `MODULE.bazel`:

```python
android = use_extension("@rules_dx//android:extensions.bzl", "android")
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["android-sdk-license"])
android.configure()
use_repo(android, "dx_androidsdk")

android_sdk_repository = use_extension("@rules_android//rules/android_sdk_repository:rule.bzl", "android_sdk_repository_extension")
override_repo(android_sdk_repository, androidsdk = "dx_androidsdk")
```

`rules_android` 0.8.1 or newer is needed. It needs build-tools 35.0.0 or
newer; the pinned ones are 35.0.0.

If `dx init --apply` did not set up your repo, add these lines to its
`.bazelrc`:

```text
build --tool_java_runtime_version=remotejdk_25
build --tool_java_language_version=17
```

`dx build`, `dx test` and `dx check` never install or sign an APK on a
device. Build one APK for both tuples with:

```sh
bazel build //android/tests/fixtures/rust_apk:app_apk_file
```

Inspect the APK with the SDK `aapt`, or run `inspect_apk_test` and
`inspect_custom_apk_test` in `//android/tests/fixtures/rust_apk` on Linux
x86_64. They check the package ID, version, SDK floors, label, activity,
library name, permissions, the requested ABI directories, the exported
`ANativeActivity_onCreate`, system-only `NEEDED` entries, the asset
bundle, and the debug signature. The custom target packages `x86_64`
only, at API 33, with its own ID and permissions.

### Run on a device

The fixture app logs `lifecycle=`, `input=` and `asset=` lines under the
`DxRustApk` tag. With the SDK host above and an emulator on
`emulator-5554`:

```sh
pkg=//android/tests/fixtures/rust_apk
tools/dx run $pkg:install $pkg:start
adb -s emulator-5554 shell input tap 200 400
adb -s emulator-5554 shell input keyevent KEYCODE_ENTER
tools/dx run $pkg:log > "$PWD/logcat.txt"
tools/dx run $pkg:device_check -- logcat "$PWD/logcat.txt" 30
```

`bazel run` works the same way. Pass absolute paths to `:device_check`,
because `bazel run` starts it in its runfiles directory. `:install_custom`
and `:start_custom` install and launch the custom package. `dx build`,
`dx test` and `dx check` never install, launch or release-sign.

To run the whole scenario, run
`tests/fixtures/rust_apk/device_run.sh <serial> <dir>` from the
repository root. It writes logs, `logcat-default.txt`,
`dumpsys-custom.txt`, `versions.txt` and `exit-codes.txt` to `<dir>`.

### Example

See [`tests/fixtures/adopt_android`](tests/fixtures/adopt_android/README.md) for a
consumer that adopts these rules end to end.

## Toolchain

### Setup

Turn the SDK on in your root `MODULE.bazel` and accept its license there:

```python
android = use_extension("@rules_dx//android:extensions.bzl", "android")

dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["android-sdk-license"])
android.configure(
    # api_level = 31,                       # 31-34, default 34
    # extra_packages = ["platform-tools"],  # and/or "emulator"
)

use_repo(
    android,
    "dx_android_sdk",
    "dx_android_ndk_linux_x86_64",
    "dx_android_build_tools_linux_x86_64",
    "dx_android_platform",
)
```

Bazel fetches each package only when a build needs it:

- the NDK (`dx_android_ndk_<exec>`)
- build-tools (`dx_android_build_tools_<host>`)
- `platforms;android-<api_level>` for `api_level` 31 to 34, default 34
  (`dx_android_platform`; the name does not depend on the level)
- through `extra_packages`: `platform-tools`
  (`dx_android_platform_tools_<host>`) and `emulator`
  (`dx_android_emulator_<exec>`, 350 to 490 MB). The emulator ships
  no system image.

`<host>` is `linux_x86_64`, `macos_arm64` or `windows_x86_64`. Windows
arm64 uses the `windows_x86_64` packages. `<exec>` is the machine that
runs the build: `linux_x86_64`, `macos_arm64` or `windows_x86_64`, and
for the NDK also `windows_arm64`, which runs the x64 NDK.

Google ships no SDK packages for Linux arm64, so there the targets are
skipped. Google ships no emulator for Windows arm64, so `emulator` there
fails with an error that names the hosts it is pinned for.

Any other `extra_packages` entry, a repeated entry, or an `api_level`
outside 31 to 34 fails with an error that names the allowed values.

The `dx_android_sdk` repository has the targets `ndk`, `zipalign`,
`apksigner_jar`, `bundletool_jar`, `android_jar`, `adb` and `emulator`.
Targets for packages you did not ask for are empty. Without a
`configure` tag, the defaults apply. Pass `mirror` to `configure` to
download from another host.

Only your root `MODULE.bazel` decides the setup:

- With a `configure` tag, that tag is used as written, and `configure`
  tags from dependencies are ignored. List every package you want.
- Without one, the defaults apply, plus the `extra_packages` your
  dependencies ask for.
- Two `configure` tags in the root module fail with
  "configure the Android SDK once".

### Registration

rules_dx registers the NDK clang toolchains for both tuples. You add no
`register_toolchains` line. The NDK comes from the `android` extension's
pinned download for the machine that runs the build. It is fetched only
after `dx_licenses.accept(ids = ["android-sdk-license"])` is in the root
module. `android.configure` is the one optional tag.

### Backend

`android_rust_apk` builds on `android_binary` from `rules_android` 0.8.1.
Manifest merge, resources, native ABI placement, DEX, and signing come
from rules_android and the pinned SDK. App Bundles come from the
rules_android `android_application` rule.

APK assembly and device install need a Linux x86_64, macOS arm64,
Windows x86_64 or Windows arm64 host. The emulator needs a Linux x86_64,
macOS arm64 or Windows x86_64 host. On an x86_64 host it runs x86_64 code;
the `arm64-v8a` library is packaged but not run there. The other tests run
on every host:

```sh
bazel test //android/...
```

On Linux arm64 this skips the APK, native-library and packaging targets.

## Platforms

### Native platforms

`@rules_dx//android` names the two supported tuples as platforms:
`android_device` (`aarch64-linux-android`) and `android_emulator`
(`x86_64-linux-android`), at API floor 31. Build one mixed Rust and C
library for both tuples with `android_native_library` from
`@rules_dx//android:defs.bzl`:

```python
load("@rules_dx//android:defs.bzl", "android_native_library")

android_native_library(
    name = "native_lib",
    rust_srcs = ["src/lib.rs"],
    c_srcs = ["native.c"],
    hdrs = ["native.h"],
)
```

Each Android platform label in `platforms` gets a `:name_<tuple>` shared
library, and `:name` groups them.

- `platforms`: default `@rules_dx//android:android_device` and
  `@rules_dx//android:android_emulator`.
- `api_level`: the NDK level to compile and link against. Default 31,
  the floor. Each level builds in its own configuration.
- `edition`: defaults to the repo Rust edition.
- `crate_features`, `rustc_flags`, `copts`, and `linkopts`: reach the
  Rust and C actions. Build scripts stay on the host toolchain.
- `compatible_with`, `deprecation`, `exec_compatible_with`, `features`,
  `restricted_to`, `tags`, `target_compatible_with`, and `testonly`:
  reach every generated target.

Unknown platforms, downgraded API levels, and unknown C++ runtimes fail
at analysis.
