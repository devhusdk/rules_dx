# AppImage

This directory helps you package a Linux binary as an AppImage with rules_dx.
The [AppImage page](https://devhusdk.github.io/rules_dx/docs/languages/appimage.html) shows setup, every rule and the tools dx runs.

## Packaging

### Use

You need no FUSE or distro packages to build or run an AppImage, and
`MODULE.bazel` needs nothing extra. Declare the package in a `BUILD.bazel`
file:

```python
load("@rules_dx//appimage:defs.bzl", "appimage_package")

appimage_package(
    name = "app",
    app_name = "app",
    binary = ":app_bin",
    data = ["greeting.txt"],
    desktop = "app.desktop",
    icon = "app.png",
    libs = [":native_shared"],
    notice = ["NOTICE.txt"],
    version = "1.2.3",
)
```

Attributes:

- `binary`: the executable, packaged as built for the target platform. The
  build fails when it needs files at run time that `data` does not list, as a
  `python_binary` or a program with its own `data` does.
- `app_name`: defaults to the target name. `desktop` must be `<app_name>.desktop`
  with the line `Exec=<app_name>`, with or without arguments such as `%U`.
  `icon` must be `<app_name>.png` or `.svg`.
- `libs`: shared libraries copied to `usr/lib`. Link the binary with
  `-Wl,-rpath,$ORIGIN/../lib`. The build fails when the binary or a library
  loads a library that is not in the image and not part of every supported
  Linux.
- `runtime`: [`native_runtime`](../deploy/README.md#shared-libraries) targets.
  An `app_local` one ships its libraries in `usr/lib` and its notice as
  `usr/share/licenses/<app_name>/<name>`. An `os_supplied` one names libraries
  that the user's system must have, such as `libGL.so.1`. Defaults to `[]`.
- `data`: files copied to `usr/share/<app_name>`. Files keep their path relative to
  their data target's package. Files a data target collects from another package
  or repo keep only their file name. A path must not contain `:`.
- `notice`: license and NOTICE files copied to `usr/share/licenses/<app_name>`.
- `version`: recorded in the identity file.

Two different `libs`, `notice` or `data` files that map to the same path
fail analysis, the step where Bazel reads BUILD files before it runs
anything. The same file listed twice is packaged once.

Outputs:

- `<name>.AppImage`
- `<name>.AppImage.identity.json`: app name and version, arch
  (`x86_64` or `aarch64`), runtime version and digest, interpreter, minimum
  glibc, image digest and a digest for every packaged file.

Inside the image, `AppRun` is a link to `usr/bin/<app_name>`. The
runtime sets `$APPDIR`.

`dx init` and `dx generate` write a `<name>_appimage` target with
`version = "1.0"` for you when a directory holds:

- `<name>.desktop`;
- `<name>.png` or `<name>.svg`;
- a `NOTICE`, `LICENSE` or `COPYING` file;
- exactly one `*_binary` target.

### Build and run

```sh
bazel build //pkg:app
```

Run the image without FUSE. Either let it extract itself on each run:

```sh
APPIMAGE_EXTRACT_AND_RUN=1 bazel-bin/pkg/app.AppImage
```

Or extract it once and run `AppRun`:

```sh
bazel-bin/pkg/app.AppImage --appimage-extract
APPDIR="$PWD/squashfs-root" squashfs-root/AppRun
```

#### Supported tuples

| Build host              | Target platform | Run host     |
| ----------------------- | --------------- | ------------ |
| Linux, macOS or Windows | `linux_x86_64`  | Linux x86_64 |
| Linux, macOS or Windows | `linux_arm64`   | Linux arm64  |

The run host needs at least the glibc in `min_glibc` of the identity file.
Images are unsigned. On macOS and Windows `bazel build //...` skips the
targets, because it builds for the host. Name the platform to build one from
any host:

```sh
dx build --platform linux_arm64 //pkg:app
```

Or set `platforms = ["linux_arm64"]` on the target.
It takes at most one platform, and two fail analysis with
`platforms takes exactly one platform, got 2`. Unset uses the
current target platform.

The [appimage_app example](tests/fixtures/appimage_app/README.md) packages a
two-package C app and runs it without FUSE.

## Toolchain

Bazel downloads this tool on first use:

| Tool                             | License |
| -------------------------------- | ------- |
| type 2 runtime (x86_64, aarch64) | MIT     |

## Platforms

AppImages build for `linux_x86_64` and `linux_arm64`. Any other target
platform fails analysis with `target platform is unsupported`.
