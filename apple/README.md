# Apple

Build, test, sign and package iOS and macOS apps with rules_dx. The
[Apple page](https://devhusdk.github.io/rules_dx/docs/languages/apple.html) lists
setup, every rule and the tools dx runs.

## Setup

You need a macOS host with Xcode. Other hosts skip the app and XCFramework
targets.

Accept the Xcode and Apple SDKs Agreement once in your root `MODULE.bazel`.
Without it, every Apple rule fails and names the license id.

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["apple-xcode-license"])
```

You don't need a `register_toolchains` line.

### Select the Xcode

The Apple rules use the Xcode version in [`pins.json`](pins.json). To choose
your own, install it and add:

```python
apple = use_extension("@rules_dx//apple:extensions.bzl", "apple")
apple.xcode(version = "16.4")
```

For both tags, only the root module counts. If Bazel selects another version for
`apple_ios_app_test`, the build stops and names the `--xcode_version` flag to
pass.

## Quality

```sh
dx lint //app:app
```

Use `dx format` or `dx typecheck` for the other checks. Turn a check off with
the tag `no-format`, `no-lint` or `no-typecheck`.

Each app declares `<name>.format`, `<name>.lint` and `<name>.typecheck`, so
don't reuse those names. Test `srcs` use `<name>_sources.*` and XCFramework
`hdrs` use `<name>_headers.*`.

The checks run on a Mac only. An `entry` library is checked on its own. If it
builds only for iOS, give it
`target_compatible_with = ["@platforms//os:ios"]`.

## Packaging

### Simulator apps

An iOS app over a Rust static library, with a test:

```python
load("@rules_dx//apple:defs.bzl", "apple_ios_app", "apple_ios_app_test")
load("@rules_dx//rust:defs.bzl", "rust_static_library")

rust_static_library(
    name = "ledger_rust",
    srcs = ["ledger.rs"],
)

apple_ios_app(
    name = "ledger_app",
    srcs = ["main.m", "LedgerAppDelegate.m"],
    hdrs = ["LedgerAppDelegate.h"],
    platforms = ["ios_sim_arm64"],
    bundle_id = "com.example.ledger",
    version = "1.0",
    library = ":ledger_rust",
    resources = ["entries.txt"],
)

apple_ios_app_test(
    name = "ledger_app_test",
    size = "large",
    srcs = ["LedgerAppTests.m"],
    app = ":ledger_app",
    device_type = "iPhone 16",
    os_version = "18.5",
)
```

```sh
bazel build //:ledger_app
bazel test //:ledger_app_test
```

The app is written to `bazel-bin/<package>/<name>.ipa`, next to
`<name>_library.txt`, which records the archs and minimum OS of what you linked.

- `bundle_id`, `version`: required.
- `platforms`: one of `ios_arm64`, `ios_sim_arm64`, `ios_sim_x86_64`.
- `srcs`: the native entry point that calls `UIApplicationMain`. For a Swift
  `@main` module use `entry` instead, never both.
- `library`: a target that links one static archive, such as
  `rust_static_library`.
- `frameworks`: [XCFramework imports](#consume-an-xcframework).
- `min_os`: the
  [oldest iOS version](../platforms/README.md#set-the-oldest-os-version), such as
  `{"ios": "18.0"}`. Tests and XCFrameworks take it too.
- `resources`, `infoplists`: you get a default `Info.plist`.

Warnings in `srcs` fail the build. Put code that has warnings in a
[`cc_objc_library`](../cc/README.md#warnings) and list it in `deps`.

An app needs `library`, `frameworks` or `entry`. The build also fails when an
archive doesn't match the platform or `min_os`.

#### Test on a simulator

`apple_ios_app_test` takes native XCTest `srcs`, Swift XCTest `deps`, or both.
It creates a new simulator of `device_type` on the exact `os_version` runtime,
runs the tests inside the app and deletes the simulator. Install the runtime
first; there is no fallback.

Booting takes minutes and counts as test time. To reuse the simulator you made
for [iOS tests](#ios-tests), set the runtime to match `os_version` and use
`device_type = "iPhone 16"`:

```text
common --@rules_dx//apple:simulator_runtime=18.5
```

Only one app test at a time can use that simulator. It removes every app you
installed there and resets its keychain before the run and after a passing run.
Without the consumer preset, add
`common --local_resources=ios_simulator=1`.

#### Swift apps

```python
apple_ios_app(
    name = "ledger_app",
    entry = ":ledger_main",
    library = ":ledger_rust",
    platforms = ["ios_sim_arm64"],
    bundle_id = "com.example.ledger",
    version = "1.0",
)
```

`entry` is the `swift_library` with your `@main` module. Don't name that file
`main.swift`.

#### Device apps

Use `ios_arm64` and a provisioning profile:

```python
apple_ios_app(
    name = "ledger_device",
    srcs = ["main.m"],
    bundle_id = "com.example.ledger",
    platforms = ["ios_arm64"],
    library = ":ledger_rust",
    provisioning_profile = "ledger_dev.mobileprovision",
    version = "1.0",
)
```

The build signs ad hoc, embeds the profile and never reads a keychain. It fails
when the profile has expired or doesn't cover `bundle_id` or an entitlement.
Simulator builds reject `provisioning_profile`.

#### Run on a simulator

```sh
dx run //:ledger_app
dx run //:ledger_app -- --device "iPhone 16"
```

dx uses the running simulator, or starts an iPhone with your newest iOS.
`--device` takes a name or UDID, `--log` follows the app's log, `--no-install`
opens the installed copy and `--no-open` only installs. Arguments after a second
`--` go to the app. See
[Run a phone app](../docs/cli/commands/run.md#run-a-phone-app) for exit codes.

#### Export a signed IPA

```python
load("@rules_dx//apple:defs.bzl", "apple_ios_export")

apple_ios_export(name = "export", app = ":ledger_device")
```

```sh
bazel run //:export -- \
    --certificate dev.p12 --password-file dev.p12.pass --out dist/Ledger.ipa
```

`--certificate` is the signing identity, `--password-file` holds its password and
`--out` must be outside `bazel-out`. Paths are relative to where you ran
`bazel`. The launcher checks the profile, certificate and entitlements, signs,
verifies, and writes a report to `<out>.txt`. Apps with extensions are not
supported.

Exit codes: `0` written, `1` verification failed, `2` bad input, profile or
certificate, `127` missing Xcode or tool, otherwise `codesign`'s code.

### iOS tests

Run a Rust or Swift test in the simulator:

```python
load("@rules_dx//swift:defs.bzl", "swift_test")

swift_test(
    name = "ledger_test",
    srcs = ["Tests/LedgerTests/LedgerTests.swift"],
    platforms = ["ios_sim_arm64"],
)
```

Create the simulator once, named `dx-template iPhone 16 iOS <runtime>`, and set
the runtime flag, for example in `user.bazelrc`:

```sh
xcrun simctl create "dx-template iPhone 16 iOS 18.5" "iPhone 16" \
    com.apple.CoreSimulator.SimRuntime.iOS-18-5
```

```text
common --@rules_dx//apple:simulator_runtime=18.5
```

```sh
bazel test //:ledger_test
```

Without the flag, or on another host, Bazel skips the test. All tests share that
one simulator, so keep `ios_simulator` at 1 (the preset does). The test has no
app and no booted system: use `apple_ios_app_test` for code that needs
`UIApplication`. `shard_count` above 1 and coverage fail.

### XCFrameworks

```python
load("@rules_dx//apple:defs.bzl", "apple_ios_xcframework")
load("@rules_dx//rust:defs.bzl", "rust_static_library")

rust_static_library(
    name = "share_rust",
    srcs = ["share.rs"],
)

apple_ios_xcframework(
    name = "share",
    bundle_id = "com.example.share",
    bundle_name = "Share",
    version = "1.4",
    hdrs = ["share_api.h"],
    library = ":share_rust",
    resources = ["rates.txt"],
    platforms = [
        "ios_arm64",
        "ios_sim_arm64",
        "ios_sim_x86_64",
    ],
)
```

```sh
bazel build //:share
```

This writes `<name>.xcframework.zip` and `<name>_xcframework.txt` to
`bazel-bin`. You need `bundle_id`, `bundle_name`, `version`, `hdrs`, `library`,
`ios_arm64` and at least one simulator platform. No header may be named like the
umbrella header (`share.h` next to `Share.h`).

#### Consume an XCFramework

```python
load("@rules_dx//apple:defs.bzl", "apple_dynamic_xcframework_import", "apple_ios_app")

apple_dynamic_xcframework_import(
    name = "share",
    xcframework_imports = glob(["Share.xcframework/**"]),
)

apple_ios_app(
    name = "till_app",
    srcs = ["main.m"],
    platforms = ["ios_sim_arm64"],
    bundle_id = "com.example.till",
    version = "2.0",
    frameworks = [":share"],
)
```

Import headers as `<Share/share_api.h>` and load resources with
`[NSBundle bundleWithIdentifier:]`.

### macOS apps

```python
load("@rules_dx//apple:defs.bzl", "apple_macos_app")
load("@rules_dx//rust:defs.bzl", "rust_static_library")

rust_static_library(
    name = "ledger_rust",
    srcs = ["ledger.rs"],
)

apple_macos_app(
    name = "ledger",
    srcs = ["main.m"],
    platforms = ["macos_arm64"],
    bundle_id = "com.example.ledger",
    version = "1.0",
    library = ":ledger_rust",
    resources = ["entries.txt"],
)
```

```sh
bazel build //:ledger
bazel run //:ledger
```

`srcs`, `entry`, `library` and `resources` work as for iOS. Also:

- `platforms`: only `macos_arm64`. There is no universal app.
- `min_os`: such as `{"macos": "15.0"}`.
- `frameworks`: `macos_dynamic_framework` targets.
- `plugins`: `macos_bundle` targets, binaries or files, placed in
  `Contents/PlugIns`.
- `infoplists`: you get a default.

The build writes `<name>.zip` and `<name>.app.identity.json`, which records what
was checked: bundle id, versions, linked libraries, contents and signature. It
fails when something loads a library from outside `/usr/lib`, `/System/Library`
or the bundle. The app is signed ad hoc; `provisioning_profile` and
`entitlements` are rejected.

### macOS signing and notarization

```python
load("@rules_dx//apple:defs.bzl", "apple_macos_notarize", "apple_macos_sign")

apple_macos_sign(name = "sign", app = ":ledger")

apple_macos_notarize(name = "notarize", app = ":ledger")
```

```sh
bazel run //:sign -- \
    --certificate developer_id.p12 --password-file developer_id.p12.pass \
    --out dist/Ledger.app
bazel run //:notarize -- --app dist/Ledger.app \
    --key AuthKey_2X9R4HXF34.p8 --key-id 2X9R4HXF34 --issuer <issuer-uuid>
```

`bazel build` and `dx check` never sign or contact Apple.

Sign flags:

- `--certificate`, `--password-file`: your Developer ID Application `.p12`.
- `--identity`: instead, the SHA-1 or exact name of an identity in your keychain,
  with `--keychain` to say which (it must be unlocked).
- `--out`: the `.app` to write, outside `bazel-out`.

Without these flags the launcher reads `DX_APPLE_SIGN_IDENTITY` and
`DX_APPLE_KEYCHAIN`. It signs nested code and then the app, with the hardened
runtime and a timestamp, and writes a report to `<out>.txt`. It refuses the
`get-task-allow` entitlement and Mach-O files in places such as
`Contents/Resources`.

Notarize flags:

- `--app`: the signed app.
- `--keychain-profile` (from `xcrun notarytool store-credentials`), or `--key`,
  `--key-id` and `--issuer`.
- `--timeout`: default `2h`.

It submits, saves Apple's log to `<app>.notary.json`, and staples when
accepted.

Exit codes for both:

- `0`: done.
- `1`: verification failed, or Apple rejected or stapling failed.
- `2`: missing or bad input or credential.
- `3`: Apple's service is unreachable, or still in progress after `--timeout`.
- `127`: Xcode or a tool is missing.
- Otherwise `codesign`'s or `notarytool`'s code.
