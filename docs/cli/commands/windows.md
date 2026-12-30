# Windows

Use this page to set up a Windows host for `dx` and Bazel. Run the PowerShell commands as the user who runs Bazel; "administrator" ones need an elevated shell.

## Git and shell

You don't need Git installed. The first time dx runs Bazel it downloads PortableGit (sha256 checked, [proxy settings](../../proxy-and-ca.md) apply) into `portable-git` under the dx cache (`%USERPROFILE%\.cache\dx`, or `DX_CACHE_DIR` / `XDG_CACHE_HOME`). dx uses it for its own `git` calls, sets `BAZEL_SH` to its bash, and adds it to the `PATH` Bazel sees. Your own shell is unchanged; install Git with `winget install --id Git.Git -e` if you want it there.

To use another bash, set `BAZEL_SH`; dx then downloads nothing. If you also run `bazel` without `dx`, set it once so both use the same bash, or Bazel restarts its server each time you switch:

```text
setx BAZEL_SH "C:\Program Files\Git\usr\bin\bash.exe"
```

Or set it for Bazel only in `user.bazelrc`:

```text
build:windows "--shell_executable=C:/Program Files/Git/usr/bin/bash.exe"
```

The bash path is part of shell actions, so Windows hosts share remote cache hits for them only with the same path. [`shell_binary` and `shell_test`](../../shell.md), and `rules_shell`'s `sh_binary` and `sh_test`, run a pinned bash instead.

## The dx shim

The shim downloads your `dx` release from `github.com` the first time and checks it against `MODULE.bazel.lock`. See [Global shim](README.md#global-shim).

## Symlinks

You don't need symlink rights. The consumer preset sets `build:windows --enable_runfiles`; without the preset, set it yourself. Without it, Python programs cannot find their imports and fail with `ModuleNotFoundError` or `Cannot find .runfiles directory`.

Symlinks save disk space and time. To use them, turn on Developer Mode (Settings, System, For developers) or grant "Create symbolic links" in Local Security Policy, sign in again, and add:

```text
startup:windows --windows_enable_symlinks
```

Without symlinks, Bazel copies every file a program or test needs. On Windows 11 24H2, Windows Server 2025 or later, copies on a [Dev Drive](https://learn.microsoft.com/windows/dev-drive/) share their disk space and finish faster. Create one and [move Bazel output](#long-paths) to it.

## Linker

The preset links Rust with rust-lld and builds Rust and C++ for the MSVC ABI. Go targets and their deps use MinGW so cgo works.

Every workspace on Windows, in any language, needs the Visual Studio Build Tools license accepted in your root `MODULE.bazel` (tags in dependencies don't count), because the tools `dx check` runs are built with MSVC:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["visual-studio-build-tools"])
```

`dx init --apply --accept-license visual-studio-build-tools` writes it for you.

## Long paths

The preset puts Bazel output in `C:/bz`. To move it, add below the preset import in `.bazelrc` (without the preset, add it with `C:/bz`):

```text
startup:windows --output_user_root=D:/bz
```

Turn on long paths in Windows (administrator) and Git:

```powershell
Set-ItemProperty -Path HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem -Name LongPathsEnabled -Value 1 -Type DWord
git config --global core.longpaths true
```

## Defender exclusions

Real-time scanning slows builds. Exclude the output root and `.cache\dx` (administrator):

```powershell
Add-MpPreference -ExclusionPath 'C:\bz'
Add-MpPreference -ExclusionPath 'C:\path\to\your\repo\.cache\dx'
```

## C/C++ toolchain

No Visual Studio install is needed: the default is Clang with the MSVC runtime and Windows SDK, downloaded once you accept the [license](#linker). To compile with MSVC itself, see [MSVC](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#msvc).

## Windows on ARM

Flutter, GHC, Playwright browsers and Doxygen have no ARM builds, so x64 ones run, and GHC programs and Flutter desktop apps you build are x64.
