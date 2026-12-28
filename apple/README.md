# Apple

This directory helps you build and package apps for Apple platforms with rules_dx.
The [Apple page](https://devhusdk.github.io/rules_dx/docs/languages/apple.html) shows setup, every rule and the tools dx runs.

## Setup

Building for Apple platforms needs a macOS host with Xcode. Other hosts
skip the app and XCFramework targets.

Accept the Xcode and Apple SDKs Agreement once in your root `MODULE.bazel`.
Without it every Apple rule fails analysis, the step where Bazel reads
BUILD files before it runs anything, and names the license id.

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["apple-xcode-license"])
```

Only the root module's `dx_licenses.accept` tags count. A tag in a dependency's
`MODULE.bazel` is ignored.

rules_dx registers the Xcode C/C++ toolchain. You add no
`register_toolchains` line.

### Select the Xcode

Without a tag, the Apple rules use the Xcode version in
[`pins.json`](pins.json). Call `apple.xcode` in your root `MODULE.bazel`
to select the version yourself:

```python
apple = use_extension("@rules_dx//apple:extensions.bzl", "apple")
apple.xcode(version = "16.4")
```

Every app, XCFramework, signing and simulator rule uses this version.
Install it first. The signing and simulator launchers look for it in
`DEVELOPER_DIR` and under `/Applications`.

Only the one `apple.xcode` tag of the root module counts. A tag in a
dependency's `MODULE.bazel` is ignored.

`apple_ios_app_test` builds with the Xcode that Bazel selects. If that is
another version, the build stops and names the `--xcode_version` flag to
pass.

C, C++, Rust and Swift programs for iOS build with any Xcode that Bazel
selects.

## Quality

To run one check of one target, name both:

```sh
dx lint //app:app
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each app also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. An `apple_ios_app_test` with `srcs` declares them as
`<name>_sources.format`, `<name>_sources.lint` and `<name>_sources.typecheck`.
An `apple_ios_xcframework` with `hdrs` declares them as `<name>_headers.format`,
`<name>_headers.lint` and `<name>_headers.typecheck`.
`dx lint //...` runs them too, unless you tag the target `manual`.

The checks run on a Mac only. The sources of `entry` belong to the library you name there, so
its own checks cover them and the app does not check them again. If that library builds only for
iOS, give it `target_compatible_with = ["@platforms//os:ios"]`. The checks of a
`swift_library` or `cc_objc_library` with that line build for the iOS simulator.

These names are reserved. If your `BUILD` file already has a target with one of
them, Bazel stops with an error that the name is already used. Rename your
target, or turn that check off with its tag.

## Packaging

### Simulator apps

Build one iOS app bundle over a Rust static library. The app is a
rules_apple `ios_application`. Building it never boots, installs, or
launches a simulator.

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

- `srcs`: the native entry point that calls `UIApplicationMain`. For a
  Swift `@main` module, set `entry` instead. Never set both. Compiler
  warnings in `srcs` fail the build, also in `apple_ios_app_test` and
  `apple_macos_app`. `--@rules_dx//config:warnings_as_errors=false` keeps
  them as warnings.
- `platforms`: exactly one of `ios_arm64`, `ios_sim_arm64` and
  `ios_sim_x86_64`.
- `min_os`: the
  [oldest iOS version](../platforms/README.md#set-the-oldest-os-version)
  the app runs on, such as `{"ios": "18.0"}`. The test and XCFramework
  rules take it too.
- `library`: any target with `CcInfo` that links one static archive,
  such as `rust_static_library`.
- `frameworks`: XCFramework imports, as in
  [Consume an XCFramework](#consume-an-xcframework).
- `infoplists`: unset gives the app a default `Info.plist`.

The app needs `library`, `frameworks`, `entry`, or a mix.

Build and test on a macOS host with Xcode:

```sh
bazel build //:ledger_app
bazel test //:ledger_app_test
```

The build writes:

- `bazel-bin/<package>/<name>.ipa`: the app.
- `bazel-bin/<package>/<name>_library.txt`: the platform, SDK, SDK
  version, `min_os`, Xcode, and each archive's arch, platform, and
  minimum OS. Linking waits for this check.

`apple_ios_app_test` creates and boots a new simulator of `device_type`
on the exact iOS `os_version` runtime. It runs the XCTest cases inside
the app, then deletes the simulator. The next test run on that host
deletes any simulator that an interrupted or timed-out run left behind.

Booting a simulator can take minutes, and it counts as test time. When
`simulator_runtime` equals `os_version` and `device_type` is
`iPhone 16`, the test runs in the simulator you created for
[iOS tests](#ios-tests). It boots that simulator when it is shut down, and
shuts it down again after the run. A run that times out leaves it booted. Set
this line, for example in your `user.bazelrc`:

```text
common --@rules_dx//apple:simulator_runtime=18.5
```

The test reserves an `ios_simulator` resource. The consumer preset declares
one. Without the preset, also add `common --local_resources=ios_simulator=1`.

One app test at a time uses that simulator on your Mac, also across
workspaces and Bazel servers. A second one fails at once and names the
test that holds the simulator. The simulator is free again when that
test ends or is killed.

Before it starts, the test removes every app you installed on that
simulator and resets its keychain. It does the same after a run that
passes. After a failed or stopped run, its app and keychain items stay
until the next app test. Everything else always stays: settings, photos,
contacts, calendars, files and the clipboard. Use another simulator for
anything you want to keep.

Install the runtime first. A missing runtime fails the test and creates
no simulator; the test never falls back to another runtime. An
`os_version` below the test's `min_os` fails analysis.

The build fails before linking when:

- the library links no static archive or lacks `CcInfo`;
- an archive misses the arch of the app's platform, is built for another
  platform (`iphoneos`, `macosx`), or needs a newer iOS than the app;
- no Xcode resolves, as on a Linux host, or Bazel resolved a different
  Xcode than the selected one;
- `min_os` is newer than the iOS SDK of the selected Xcode;
- `srcs` and `entry` are both empty or both set, `bundle_id` or
  `version` is missing or malformed, `min_os` is not a version the app
  can run on, or `library`, `frameworks`, and `entry` are all empty.

#### Swift apps

`entry` takes any `CcInfo` or `SwiftInfo` target that holds the `@main`
module, such as a `swift_library` from `@rules_dx//swift:defs.bzl`.
`swift_library` keeps `alwayslink` on, so the `@main` module stays
linked. Name the file something other than `main.swift`.

Use `swift_binary` and `swift_test` for a macOS-native Swift tool; they
need no simulator.

```python
apple_ios_app(
    name = "ledger_app",
    entry = ":ledger_main",
    library = ":ledger_rust",
    platforms = ["ios_sim_arm64"],
    bundle_id = "com.example.ledger",
    version = "1.0",
)

apple_ios_app_test(
    name = "ledger_app_test",
    app = ":ledger_app",
    deps = [":ledger_xctests"],
    device_type = "iPhone 16",
    os_version = "18.5",
)
```

`apple_ios_app_test` takes `srcs` for native XCTest sources, `deps` for
Swift XCTest modules, or both. It runs on the simulator only.

Simulator builds sign ad hoc, so setting `provisioning_profile` fails
there. On non-Apple hosts the app targets are incompatible, and Bazel
skips them.

#### Device apps

Set `platforms = ["ios_arm64"]` and
`provisioning_profile` to a `.mobileprovision` file:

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

```sh
bazel build //:ledger_device
```

Device builds sign ad hoc and embed the profile. They never read a
keychain, even when `signing_certificate_name` is set. The build fails
when the profile has expired, does not cover `bundle_id`, or does not
allow an entitlement.

#### Run on a simulator

Install the app on a simulator and open it:

```sh
dx run //:ledger_app
```

dx uses the simulator that is running. If none is, it starts an iPhone with
the newest iOS you have. To pick one, pass its name or UDID:

```sh
dx run //:ledger_app -- --device "iPhone 16"
```

- `--log` follows the app's log until you press Ctrl-C.
- `--no-install` opens the copy that is already on the simulator.
- `--no-open` installs the app and does not open it.
- Arguments after a second `--` go to the app itself.

See [Run a phone app](../docs/cli/commands/run.md#run-a-phone-app) for the
exit codes.

#### Export a signed IPA

Export a device app with a launcher:

```python
load("@rules_dx//apple:defs.bzl", "apple_ios_export")

apple_ios_export(name = "export", app = ":ledger_device")
```

```sh
bazel run //:export -- \
    --certificate dev.p12 --password-file dev.p12.pass --out dist/Ledger.ipa
```

Flags:

- `--certificate`: the signing identity `.p12` file.
- `--password-file`: the file holding the `.p12` password.
- `--out`: the `.ipa` to write, outside `bazel-out`.

Relative paths resolve against the directory you ran `bazel` from.
`app` must be a device `apple_ios_app`. Other targets fail analysis.

The launcher checks that:

- the IPA embeds the declared profile;
- the profile has not expired and covers the bundle id;
- the app's entitlements are in the profile;
- the certificate is in the profile's `DeveloperCertificates`.

It signs `Frameworks/*`, then the app. Then it checks the result:
`codesign --verify --deep --strict`, the team, `arm64` only, the
`iphoneos` platform, and an unchanged file list. Apps with extensions
fail.

It writes `<out>` and `<out>.txt`, which records the bundle id, team,
profile name, UUID and expiry, certificate SHA-1, signing authority,
entitlement keys, archs, platform, and minimum OS.

The certificate and password are never Bazel inputs. The identity goes
into a temporary keychain that is deleted on exit, and the keychain
search list is restored.

The launcher exits with:

- `0` when the IPA and report are written;
- `1` when the signed app fails verification;
- `2` when an input is missing or bad, or the profile or certificate is
  rejected;
- `127` when the selected Xcode or a tool is missing;
- `codesign`'s own code when signing fails.

### iOS tests

Run a Rust or Swift test in the iOS Simulator. Give it an iOS simulator
platform:

```python
load("@rules_dx//swift:defs.bzl", "swift_test")

swift_test(
    name = "ledger_test",
    srcs = ["LedgerTests.swift"],
    platforms = ["ios_sim_arm64"],
)
```

Tell Bazel which iOS runtime your Mac has, for example in your
`user.bazelrc`. The consumer preset declares one `ios_simulator` resource.
Keep it at 1: all tests share one simulator, and a second app test beside the
first fails. Without the preset, also add
`common --local_resources=ios_simulator=1`.

```text
common --@rules_dx//apple:simulator_runtime=18.5
```

Create the simulator the tests run in. Its name must be
`dx-template iPhone 16 iOS <runtime>`:

```sh
xcrun simctl create "dx-template iPhone 16 iOS 18.5" "iPhone 16" \
    com.apple.CoreSimulator.SimRuntime.iOS-18-5
```

The tests run without booting it. `apple_ios_app_test` boots it itself.

Then run the test:

```sh
bazel test //:ledger_test
```

Without the runtime flag, or on another host, Bazel skips the test.

The test gets its `env`, `args`, runfiles and working directory as on
macOS. It has no app around it and no booted system, so test code that
needs `UIApplication` or a system service with `apple_ios_app_test`.

`shard_count` above 1 and coverage fail with an error that names the
test.

### XCFrameworks

Build one XCFramework over a Rust static library and public headers. The
bundle is a rules_apple `apple_xcframework`. Each slice builds for its
own platform.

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

Build on a macOS host with Xcode:

```sh
bazel build //:share
```

The build writes:

- `bazel-bin/<package>/<name>.xcframework.zip`, with
  `<bundle_name>.xcframework` inside. It appears only after every check
  passes.
- `bazel-bin/<package>/<name>_xcframework.txt`: each slice's library
  identifier, platform, minimum OS, and install name.

Each platform is `ios_arm64`, `ios_sim_arm64` or `ios_sim_x86_64`. The
framework needs `ios_arm64` and at least one simulator platform.

The build fails when:

- a platform is not an iOS platform or is listed twice, or `ios_arm64` or
  every simulator platform is missing;
- `hdrs`, `bundle_id`, `version`, or `library` is missing or malformed,
  `min_os` is malformed or newer than the iOS SDK of the selected Xcode,
  or a resource path is empty or absolute;
- a public header has the umbrella header's name in any case, such as
  `share.h` next to `Share.h`;
- the library links no static archive, or an archive misses the slice's
  arch, is built for another platform, or needs a newer iOS than the
  framework;
- the XCFramework misses a declared slice, carries an undeclared one, or
  lists one twice;
- a slice binary is built for another platform, needs a newer iOS than
  the framework, or has the wrong install name;
- a slice misses its module map, a public header, a resource, or the
  declared bundle identifier, version, or minimum OS;
- no Xcode resolves, or Bazel resolved a different Xcode than the
  selected one.

#### Consume an XCFramework

Import the unpacked XCFramework with `apple_dynamic_xcframework_import`
from rules_apple, and pass it in `frameworks`:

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

Your sources import `<Share/share_api.h>`. The app embeds the framework
under `Frameworks/`. Load its resources with
`[NSBundle bundleWithIdentifier:]`.

`bazel-bin/<package>/<name>_library.txt` records each framework binary's
arch, platform, and minimum OS. The app build fails when the imported
XCFramework has no slice for the app's platform, or the slice binary
misses the arch, is built for another platform, or needs a newer iOS
than the app.

### macOS apps

Build one macOS app bundle over a Rust static library. The bundle is a
rules_apple `macos_application`. `apple_macos_app` checks it and ships
it signed ad hoc.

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

- `platforms`: at most one platform, `macos_arm64`. Unset uses the
  current target platform. The bundle always builds for `macos_arm64`, so
  there is no universal app: two platforms fail with
  "platforms takes exactly one platform, got 2", and an x86_64
  macOS platform fails with "arch 'x86_64' is outside macos".
- `min_os`: the
  [oldest macOS version](../platforms/README.md#set-the-oldest-os-version)
  the app runs on, such as `{"macos": "15.0"}`.
- `srcs`: the native entry point. For a Swift `@main` module, set
  `entry` instead. Never set both.
- `library`: any target with `CcInfo` that links one static archive,
  such as `rust_static_library`.
- `frameworks`: `macos_dynamic_framework` targets, checked by bundle
  name under `Contents/Frameworks`.
- `plugins`: `macos_bundle` targets, checked as `<bundle_name>.bundle`,
  binaries, or files placed by their package-relative path under
  `Contents/PlugIns`.
- `infoplists`: unset gives the app a default `Info.plist`.

The app needs `srcs` or `entry`, `library`, or both.

```sh
bazel build //:ledger
bazel run //:ledger
```

`bazel run` unpacks the app into a temporary directory and runs its
executable with your arguments.

The build writes:

- `bazel-bin/<package>/<name>.zip`: the app, copied only after every
  check passes. This is the checked artifact.
- `bazel-bin/<package>/<name>.app.identity.json`: what the checks saw.

The identity JSON holds `identity` (`bundle_id`, `executable`,
`version`, `min_os`), `target` (`arch`, `platform`, `sdk_version`,
`xcode`, `minos`), `linkage` (`rpaths`, `loads`), `contents`
(`frameworks`, `plugins`, `resources`), and `signing` (`signature`,
`executable_sha256`).

The app builds for `macos_arm64`. The check fails the build when:

- `min_os` is newer than the macOS SDK of the selected Xcode;
- an `Info.plist` key, the architecture, or the build platform differs
  from the declaration;
- a Mach-O file needs a newer macOS than the app;
- a file has an rpath or a load outside `/usr/lib`, `/System/Library`,
  and the bundle, or an `@rpath` load missing from the bundle;
- a declared framework, plugin, or resource is missing;
- the signature is not ad hoc.

Building signs ad hoc only, whatever `--macos_signing_cert_name` says.
`provisioning_profile` and `entitlements` are rejected. To sign, use
[macOS signing and notarization](#macos-signing-and-notarization).
`--norun_validations` skips the check as a validation, but the check
still runs for `<name>.zip`.

### macOS signing and notarization

Sign and notarize a macOS app with two launchers. `app` must provide
rules_apple's `AppleBundleInfo`, as `macos_application` and
`apple_macos_app` do:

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

`bazel build` and `dx check` only write a small metadata file for these
targets. They never sign anything or contact Apple. Both launchers need a
macOS host with Xcode. Relative paths resolve against the directory you
ran `bazel` from. An `app` that is not a macOS `.app` fails analysis.

#### Sign

Flags:

- `--certificate`: the Developer ID Application identity `.p12` file.
- `--password-file`: the file holding the `.p12` password.
- `--identity`: instead of the two flags above, the SHA-1 or name of a
  code signing identity that is already in a keychain. A name must match
  exactly one identity.
- `--keychain`: with `--identity`, the keychain to search. It must be
  unlocked. Without it, the user keychain search list is used.
- `--out`: the `.app` to write, outside `bazel-out`.

When no credential flag is given, the launcher reads the identity from
`DX_APPLE_SIGN_IDENTITY` and the keychain from `DX_APPLE_KEYCHAIN`.

The launcher unpacks the built app and signs it inside out. In each
bundle it signs, in order:

1. each entry in `Contents/Frameworks`;
2. each entry in `Contents/PlugIns`, `Contents/XPCServices`,
   `Contents/Helpers`, and `Contents/Library/LoginItems`,
   `SystemExtensions`, `QuickLook` and `Spotlight`, signing the nested
   code of each nested bundle first;
3. any other Mach-O file in `Contents/MacOS`;
4. the bundle itself.

Nested code keeps its own entitlements through
`--preserve-metadata=entitlements`. The app itself gets the target's
entitlements. Every call uses `--force --options runtime --timestamp`.
That replaces the ad hoc build signature, turns on the hardened runtime,
and attaches Apple's secure timestamp. It never signs with `--deep`.

Input that fails before signing:

- entitlements on the app or on nested code that set
  `com.apple.security.get-task-allow`;
- a nested bundle without `Contents/Info.plist`;
- code nested inside a framework;
- a Mach-O file anywhere else, such as `Contents/Resources`. It would
  keep its ad hoc signature and fail notarization.

After signing, the launcher checks `codesign --verify --deep --strict`
and that `codesign -dvv` shows the runtime flag, a timestamp, and a
signing authority. It then writes `<out>` and `<out>.txt`, which records
the bundle id, team, signing authority, certificate SHA-1, timestamp,
entitlement keys, archs, and the runtime flag.

The certificate and password are never Bazel inputs. A `.p12` identity
goes into a temporary keychain that is deleted on exit, and the keychain
search list is restored. An `--identity` is used where it is and no
keychain is changed.

#### Notarize

Flags:

- `--app`: the signed `.app` to notarize and staple.
- `--keychain-profile`: a profile stored with
  `xcrun notarytool store-credentials`.
- `--key`, `--key-id`, `--issuer`: an App Store Connect API key file,
  its key id, and the issuer id. Use these three or `--keychain-profile`,
  not both.
- `--timeout`: how long `notarytool` waits, `2h` by default.

The launcher checks that the app's bundle id is the target's bundle id
and that the app carries a hardened runtime signature that is not ad hoc.
It zips the app with `ditto`, submits it with `xcrun notarytool submit
--wait`, and reads the submission status from the JSON output. It always
fetches the notary log to `<app>.notary.json`. Only an `Accepted`
submission is stapled; the launcher then runs `xcrun stapler validate`
and `spctl --assess --type execute`.

Only file paths of secrets are passed to the tools. The launchers never
print the password or key contents.

Both launchers exit with:

- `0` when the signed app and report are written, or the app is
  notarized and stapled;
- `1` when the signed app fails verification, Apple does not accept the
  submission, or stapling or assessment fails;
- `2` when an input or credential is missing or bad;
- `3` when the Apple timestamp or notary service is unreachable, or the
  submission is still `In Progress` after `--timeout`;
- `127` when the selected Xcode or a tool is missing;
- `codesign`'s or `notarytool`'s own code for other failures.
