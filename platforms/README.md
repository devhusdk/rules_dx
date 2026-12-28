# Platforms

Set `platforms` on a rule to choose what it builds for:

```starlark
load("@rules_dx//rust:defs.bzl", "rust_binary")

rust_binary(
    name = "agent",
    srcs = ["main.rs"],
    platforms = ["linux_arm64"],
)
```

`dx build //:agent` now builds for Linux on arm64 from any host. Dependencies build for the same platform.

Each entry is a platform name (`linux_x86_64`), an OS name (`linux`) or your
own `platform` target. Without `platforms`, a target builds for the host, or
for what you pass:

```sh
dx build --platform linux_arm64 //:agent
```

If the build's platform isn't listed, the target builds for the first entry.
For an OS name, that is the first full name in the list with that OS, or else:

| OS        | Default          |
| --------- | ---------------- |
| `android` | `android_arm64`  |
| `ios`     | `ios_arm64`      |
| `linux`   | `linux_x86_64`   |
| `macos`   | `macos_arm64`    |
| `wasip1`  | `wasip1_wasm32`  |
| `web`     | `web_wasm32`     |
| `windows` | `windows_x86_64` |

Add `_musl` (`linux_x86_64_musl`, `linux_arm64_musl`) to link against musl
instead of glibc. `dx` itself needs a glibc distribution, so it doesn't run on
Alpine. The
[support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html)
lists the names and which hosts can't build them.

## Build for every listed platform

`dx build` builds each target for one platform. In CI, build all of them
([details](../docs/cli/commands/build.md#platforms)):

```sh
dx build --all-platforms //...
```

## Pick values per platform

`platform_select` picks a value for the platform the target builds for:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")
load("@rules_dx//platforms:defs.bzl", "platform_select")

cc_binary(
    name = "agent",
    srcs = ["main.cc"],
    linkopts = platform_select({
        "android": ["-llog", "-lm"],
        "posix": ["-lm"],
        "default": [],
    }),
)
```

A key is, from most to least specific: a platform name (`linux_arm64`), an OS
name (`linux`), a group (`apple` for iOS and macOS, `posix` for Android, iOS,
Linux and macOS, `wasm` for WASI and web), or `default`. Without `default`,
unmatched platforms fail the build. When two groups cover the same OS, add a key
for that OS.

## Set the oldest OS version

`min_os` on a binary, test or app sets the oldest Android, iOS or macOS it runs
on, for everything it links:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "agent",
    srcs = ["main.cc"],
    min_os = {"macos": "15.0"},
)
```

Defaults are under `min_os` in [platforms.json](platforms.json); they are also
the lowest supported. On iOS, the build checks C, C++, Rust and Swift programs
after linking.

On a library, `min_os` only checks: an app that builds it for an older version
fails and names the library, so set `min_os` on the app. A library with
`min_os` is tagged `manual`; `//...` builds it through `<name>_min_os`. Depend
on `<name>`.

## Package for several platforms

Leave `platforms` out of the libraries. The packaging rule builds them for each platform it lists:

```starlark
load("@rules_dx//android:defs.bzl", "android_apk")

android_apk(
    name = "app",
    app_id = "com.example.app",
    min_os = {"android": "33"},
    platforms = [
        "android_arm64",
        "android_x86_64",
    ],
    version_code = 1,
    version_name = "1.0",
    deps = [":native"],
)
```

What each packaging rule takes and makes:

- [Android apps](../android/README.md)
- [Apple apps and frameworks](../apple/README.md)
- [AppImage](../appimage/README.md)
- [MSIX](../msix/README.md)
- [Container images and releases](../deploy/README.md)

## Run tests

A test needs an execution platform that matches what it builds for. Except
`wasip1_wasm32`, which runs under Wasmtime on your machine.

## Build WebAssembly

`wasip1_wasm32` is for modules outside a browser, `web_wasm32` for the browser.

| Language                              | `wasip1_wasm32`                         | `web_wasm32`                                    |
| ------------------------------------- | --------------------------------------- | ----------------------------------------------- |
| [C](../cc/README.md#webassembly)      | Builds and tests                        | Code that needs no C library                    |
| [C++](../cc/README.md#webassembly)    | Code that needs no C++ standard library | Code that needs no C library                    |
| [Dart](../dart/README.md#web)         | No                                      | Builds                                          |
| [Go](../go/README.md#webassembly)     | Builds and tests                        | Builds                                          |
| [Rust](../rust/README.md#webassembly) | Builds and tests                        | Builds, and tests with `rust_wasm_bindgen_test` |
| [Zig](../zig/README.md#webassembly)   | Builds and tests                        | Builds                                          |

Other languages fail and name the platform they can't build for.
