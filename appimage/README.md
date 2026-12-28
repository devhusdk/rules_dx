# AppImage

Package a Linux binary as an AppImage. The
[AppImage page](https://devhusdk.github.io/rules_dx/docs/languages/appimage.html) lists
setup, every rule and the tools dx runs.

## Packaging

### Use

You need no FUSE, distro packages or `MODULE.bazel` changes.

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

- `binary`: the executable. Anything it reads at run time must be in `data`.
- `app_name`: defaults to the target name. `desktop` must be `<app_name>.desktop`
  with `Exec=<app_name>` (arguments such as `%U` are fine), and `icon`
  `<app_name>.png` or `.svg`.
- `libs`: shared libraries for `usr/lib`; link the binary with
  `-Wl,-rpath,$ORIGIN/../lib`. The build fails if something loads a library that
  is neither in the image nor part of every supported Linux.
- `runtime`: [`native_runtime`](../deploy/README.md#shared-libraries) targets.
  `app_local` ones ship in the image; `os_supplied` ones name libraries the
  user's system must have, such as `libGL.so.1`.
- `data`: files for `usr/share/<app_name>`, keeping their path relative to their
  package. Paths can't contain `:`.
- `notice`: license and NOTICE files.
- `version`: recorded in the identity file.

You get `<name>.AppImage` and `<name>.AppImage.identity.json` (version, arch,
minimum glibc and digests of every packaged file).

`dx generate` writes a `<name>_appimage` target when a directory has
`<name>.desktop`, `<name>.png` or `.svg`, a `NOTICE`, `LICENSE` or `COPYING`
file, and exactly one `*_binary`.

### Build and run

```sh
bazel build //pkg:app
APPIMAGE_EXTRACT_AND_RUN=1 bazel-bin/pkg/app.AppImage
```

That runs without FUSE. You can also extract once and start `AppRun`:

```sh
bazel-bin/pkg/app.AppImage --appimage-extract
APPDIR="$PWD/squashfs-root" squashfs-root/AppRun
```

#### Supported tuples

| Build host              | Target platform | Run host     |
| ----------------------- | --------------- | ------------ |
| Linux, macOS or Windows | `linux_x86_64`  | Linux x86_64 |
| Linux, macOS or Windows | `linux_arm64`   | Linux arm64  |

The run host needs at least the identity file's `min_glibc`. Images are unsigned.
From macOS or Windows, or to cross-build, name the platform or set
`platforms = ["linux_arm64"]` on the target:

```sh
dx build --platform linux_arm64 //pkg:app
```

See the [appimage_app example](tests/fixtures/appimage_app/README.md) for a
complete C app.

## Toolchain

Bazel downloads this tool on first use:

| Tool                             | License |
| -------------------------------- | ------- |
| type 2 runtime (x86_64, aarch64) | MIT     |

## Platforms

`linux_x86_64` and `linux_arm64` targets only.
