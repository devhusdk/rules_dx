# Windows

Use this page to set up a Windows host so `dx` and Bazel work. Run the PowerShell
commands as the user who runs Bazel. Commands marked administrator need an
elevated shell.

## Git and shell

`dx` needs no Git install. On Windows, the first time a command runs Bazel, `dx` downloads
PortableGit from the git-for-windows/git GitHub releases. It checks the sha256 of the download
against the pinned value and unpacks it into `portable-git` under the dx cache
(`%USERPROFILE%\.cache\dx`, or `DX_CACHE_DIR` or `XDG_CACHE_HOME` when set). Later runs reuse it.
Other hosts download nothing. The download follows the settings in
[Corporate proxy and custom CA](../../proxy-and-ca.md).

`dx` uses that PortableGit in three ways:

- It runs every `git` command of its own with PortableGit's `git.exe`.
- It sets `BAZEL_SH` to PortableGit's `usr\bin\bash.exe` for Bazel. Bazel runs genrules,
  `ctx.actions.run_shell` and other shell actions, `--run_under` and `--script_path` commands with
  that bash.
- It puts PortableGit's `cmd` directory first and its `usr\bin` directory last on the `PATH` Bazel sees.

Your own shell and your own `git` commands are not changed. Install Git for Windows if you want
`git` there, for example with `winget install --id Git.Git -e`.

The path of that bash is on the command line of each shell action, so Windows hosts share remote
cache hits for these actions only when bash has the same path on each of them.

[`shell_binary` and `shell_test`](../../shell.md) targets built for Windows run a pinned bash from their
runfiles. `sh_binary` and `sh_test` of `rules_shell` run the same bash, through the `sh_toolchain` that
rules_dx registers for Windows targets.

To use another bash, set `BAZEL_SH`. `dx` then does not download PortableGit and keeps your value
and the git on your `PATH`. If the download or unpacking fails, `dx` prints a warning and leaves the
shell choice to Bazel.

If you also run `bazel` without `dx`, the two can pick different bash programs. Bazel then restarts
its server each time you switch, and the next build analyzes again. Set `BAZEL_SH` once so both use
the same bash, for example the one from Git for Windows:

```text
setx BAZEL_SH "C:\Program Files\Git\usr\bin\bash.exe"
```

Then open a new terminal.

To set the shell for Bazel only, set `--shell_executable` in `user.bazelrc`:

```text
build:windows "--shell_executable=C:/Program Files/Git/usr/bin/bash.exe"
```

## The dx shim

The `dx` shim downloads the `dx` release that your `MODULE.bazel` names from
GitHub and checks it against the sha256 in `MODULE.bazel.lock`. It caches the binary in
`%USERPROFILE%\.cache\dx`, or `DX_CACHE_DIR` or `XDG_CACHE_HOME` when set. It
needs network access to `github.com` the first time. For proxy and custom CA setup, see
[Corporate proxy and custom CA](../../proxy-and-ca.md).

## Symlinks

You don't need the right to create symlinks. The consumer preset sets
`build:windows --enable_runfiles`, which gives each program a runfiles tree, a directory with the
files it needs at run time. Without symlinks, Bazel copies those files into the tree.

Set that flag if you don't use the preset. Without it, Python programs, such as the one that
runs Cabal, stop with `Cannot find .runfiles directory`.

Symlinks save the disk space and time of the copies. To use them, turn on Developer Mode in
Settings, under System, then For developers. Or grant the "Create symbolic links" right to your
user in Local Security Policy, under User Rights Assignment. Sign out and in again afterwards.

Then add this to `.bazelrc` or `user.bazelrc`:

```text
startup:windows --windows_enable_symlinks
```

## Linker

The consumer preset links Rust with rust-lld on Windows. It also sets the host
and execution platform to `//tools/platforms:windows_msvc_host`, so rustc and
the C++ toolchain both use the MSVC ABI.

Go targets and their dependencies build with MinGW instead, so cgo works.
Rust code under a Go target links with the C toolchain.

The MSVC runtime and the Windows SDK need the Visual Studio Build Tools
license accepted in the root `MODULE.bazel`:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["visual-studio-build-tools"])
```

`dx init --apply --accept-license visual-studio-build-tools` writes these lines.
Without them, a build step that needs the MSVC runtime or the Windows SDK fails
and names the license id. Nothing is downloaded for targets that never compile
or link with the C++ toolchain.

Only the root module's `dx_licenses.accept` tags count. A tag in a dependency's
`MODULE.bazel` is ignored.

## Long paths

The consumer preset keeps Bazel output in `C:/bz`, a short folder, so you have nothing to set
for it. To use another folder, add a line like this to `.bazelrc`, below the preset import:

```text
startup:windows --output_user_root=D:/bz
```

Without the preset, add `startup:windows --output_user_root=C:/bz` yourself.

Turn on long paths in Windows (administrator):

```powershell
Set-ItemProperty -Path HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem -Name LongPathsEnabled -Value 1 -Type DWord
```

Turn on long paths in Git:

```powershell
git config --global core.longpaths true
```

## Defender exclusions

Real-time scanning of the output root and `.cache\dx` slows builds. Exclude both
(administrator):

```powershell
Add-MpPreference -ExclusionPath 'C:\bz'
Add-MpPreference -ExclusionPath 'C:\path\to\your\repo\.cache\dx'
```

Use the path from `--output_user_root` if you chose another one.

## C/C++ toolchain

The default C/C++ toolchain needs no Visual Studio install. It is Clang with the
MSVC runtime and the Windows SDK, which Bazel downloads after you accept the
license in [Linker](#linker). To compile with MSVC itself, see
[MSVC](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#msvc).
