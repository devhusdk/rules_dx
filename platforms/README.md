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

| OS | Default |
| --- | --- |
| `android` | `android_arm64` |
| `ios` | `ios_arm64` |
| `linux` | `linux_x86_64` |
| `macos` | `macos_arm64` |
| `web` | `web_wasm32` |
| `windows` | `windows_x86_64` |

A test runs on the platform it builds for, so it needs a registered execution platform of that kind.
