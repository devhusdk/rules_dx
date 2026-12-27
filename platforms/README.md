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

Each entry is a platform name like `linux_x86_64`, an OS name like `linux`, or the label of your own `platform` target. A target without `platforms` builds for the platform of the build: the host, or the one you pass to `dx`:

```sh
dx build --platform linux_arm64 //:agent
```

When the build is for none of the listed platforms, the target builds for the first entry. If that entry is an OS name, the target builds for the first full name in the list with that OS, or else for this default:

| OS        | Default          |
| --------- | ---------------- |
| `android` | `android_arm64`  |
| `ios`     | `ios_arm64`      |
| `linux`   | `linux_x86_64`   |
| `macos`   | `macos_arm64`    |
| `wasip1`  | `wasip1_wasm32`  |
| `web`     | `web_wasm32`     |
| `windows` | `windows_x86_64` |

To link a Linux program against musl instead of glibc, add `_musl` to the name: `linux_arm64_musl` or `linux_x86_64_musl`.

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the names, and the hosts that can't build for them.

On Linux, `dx` runs only on distributions that use glibc. It does not run on musl distributions such as Alpine.

## Build for every listed platform

`dx build` builds a target for one platform. In CI, build each target for every platform it lists:

```sh
dx build --all-platforms //...
```

[`dx build`](../docs/cli/commands/build.md#platforms) lists what it does with failures and skipped targets.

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

A key is one of these. The most specific key wins.

1. A platform name, such as `linux_arm64`.
2. An OS name, such as `linux`.
3. A group: `apple` (iOS and macOS), `posix` (Android, iOS, Linux and macOS) or `wasm` (WASI and web).
4. `default`, for every other platform. Without it, those platforms fail the build.

When two groups cover the same OS, add a key for that OS.

## Set the oldest OS version

`min_os` on a binary, test or app sets the oldest version of Android, iOS or macOS it runs on. It covers everything the target links:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "agent",
    srcs = ["main.cc"],
    min_os = {"macos": "15.0"},
)
```

An OS you leave out keeps its default. The defaults are also the lowest versions rules_dx supports. They are under `min_os` in [platforms.json](platforms.json).

For iOS, the build checks each C, C++, Rust and Swift binary and test after linking. It fails when the program is built for another platform or needs a newer iOS version.

On a library, `min_os` only checks. An app, binary or test that builds the library for an older version fails with an error that names the library and the version it needs. Set `min_os` on that app, binary or test.

A library with `min_os` is tagged `manual`. `//...` builds and lints it at its own `min_os` through the target `<name>_min_os`. Depend on `<name>`, never on `<name>_min_os`.

A library that lists its own `platforms` builds for its `min_os` when it moves to its platform.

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

How many platforms a rule takes, and what it makes for each:

- [Android apps](../android/README.md)
- [Apple apps and frameworks](../apple/README.md)
- [AppImage](../appimage/README.md)
- [MSIX](../msix/README.md)
- [Container images and releases](../deploy/README.md)

## Run tests

A test runs on the platform it builds for, so it needs an execution platform of that kind. A test with `platforms = ["wasip1_wasm32"]` needs none: it runs under Wasmtime on the host.

## Build WebAssembly

Two platform names build WebAssembly: `wasip1_wasm32` for modules that run outside a browser, and `web_wasm32` for the browser.

| Language                              | `wasip1_wasm32`                         | `web_wasm32`                                    |
| ------------------------------------- | --------------------------------------- | ----------------------------------------------- |
| [C](../cc/README.md#webassembly)      | Builds and tests                        | Code that needs no C library                    |
| [C++](../cc/README.md#webassembly)    | Code that needs no C++ standard library | Code that needs no C library                    |
| [Dart](../dart/README.md#web)         | No                                      | Builds                                          |
| [Go](../go/README.md#webassembly)     | Builds and tests                        | Builds                                          |
| [Rust](../rust/README.md#webassembly) | Builds and tests                        | Builds, and tests with `rust_wasm_bindgen_test` |
| [Zig](../zig/README.md#webassembly)   | Builds and tests                        | Builds                                          |

A rule of any other language fails and names the platform it cannot build for.

What is missing, and why:

- C++ has no standard library on `wasip1_wasm32`: the LLVM toolchain does not build one for WASI yet.
- `web_wasm32` has no C library, because a browser has no system calls for one to use.
- Dart has no `wasip1_wasm32`: the WebAssembly that its compiler writes needs a JavaScript host.
