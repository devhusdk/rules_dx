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
- It sets `BAZEL_SH` to PortableGit's `usr\bin\bash.exe` for Bazel. Bazel runs `--run_under` and
  `--script_path` commands with that bash.
- It puts PortableGit's `cmd` directory first and its `usr\bin` directory last on the `PATH` Bazel sees.

Your own shell and your own `git` commands are not changed. Install Git for Windows if you want
`git` there, for example with `winget install --id Git.Git -e`.

Genrules, `ctx.actions.run_shell` and other shell actions don't use `BAZEL_SH`. The consumer
preset sets `common:windows --shell_executable_target=@rules_dx//core/msys2:bash`, a pinned MSYS2
bash. Bazel downloads it like any other pinned tool, and its `usr/bin` files and its mount table
`etc/fstab` are inputs of each shell action, so drive paths such as `/c/...` resolve in a sandbox
too. `/tmp` is the Windows temp directory, the one `TMP` names. Each action then has the same key on every Windows host, whatever the install
path, so these actions share remote cache hits. Windows on Arm runs the same x86_64 bash under
emulation.

`sh_binary` and `sh_test` targets built for Windows run the same pinned bash from their runfiles,
through the `sh_toolchain` that rules_dx registers for Windows targets.

To use another bash, set `BAZEL_SH`. `dx` then does not download PortableGit and keeps your value
and the git on your `PATH`. Inside `bazel run`, `dx` removes a `BAZEL_SH` that the outer Bazel
auto-detected. If the download or unpacking fails, `dx` prints a warning and leaves the shell choice to Bazel.

To set the shell for Bazel only, use `user.bazelrc`. `--shell_executable` sets the shell of
`--run_under` and `--script_path`; `--shell_executable_target` takes a target whose executable is the
shell of genrules and other shell actions:

```text
build:windows "--shell_executable=C:/Program Files/Git/usr/bin/bash.exe"
build:windows --shell_executable_target=//tools:my_bash
```

## The dx shim

The `dx` shim downloads the `dx` release that your `MODULE.bazel` names from
GitHub and checks its sha256. It caches the binary in
`%USERPROFILE%\.cache\dx`, or `DX_CACHE_DIR` or `XDG_CACHE_HOME` when set. It
needs network access to `github.com` the first time. For proxy and custom CA setup, see
[Corporate proxy and custom CA](../../proxy-and-ca.md).

## Symlinks

You don't need the right to create symlinks: no Developer Mode and no administrator
rights. The consumer preset sets two flags:

- `build:windows --enable_runfiles` gives each program a runfiles tree, a directory with the
  files it needs at run time.
- `startup:windows --nowindows_enable_symlinks` makes Bazel copy files instead of linking
  them.

Symlinks save the disk space and time of the copies. To turn them on:

1. Turn on Developer Mode in Settings, under System, then For developers. Or grant your user
   the "Create symbolic links" right in Local Security Policy, under User Rights Assignment,
   then sign out and in again.
2. Add this line to `user.bazelrc` for yourself, or to `.bazelrc` below the `.dx/bazelrc`
   import for your whole team:

   ```text
   startup:windows --windows_enable_symlinks
   ```

`bazel` and `dx` both read it. Keep the `:windows` part: the preset wins over a plain
`startup` line. The Bazel server restarts on the next command. You can change the line at any
time, and you need not clean anything. Files that are already built stay copies or links until
Bazel builds them again.

Without the right, a build with symlinks on fails with `failed to create symbolic
link`. Do step 1, or remove the line.

If your team's `.bazelrc` turns symlinks on and you can't use them, add this to
`user.bazelrc`:

```text
startup:windows --nowindows_enable_symlinks
```

## Linker

The consumer preset links Rust with rust-lld on Windows. It also sets the host
and execution platform to `//tools/platforms:windows_msvc_host`, so rustc and
the C++ toolchain both use the MSVC ABI.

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

## Long paths

Use a short output root. Add this to `.bazelrc`:

```text
startup:windows --output_user_root=C:/bz
```

Turn on long paths in Windows (administrator):

```powershell
Set-ItemProperty -Path HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem -Name LongPathsEnabled -Value 1 -Type DWord
```

Turn on long paths in Git:

```powershell
git config --global core.longpaths true
```

## Defender exclusions

Real-time scanning of the output root and `.dx` slows builds. Exclude both
(administrator):

```powershell
Add-MpPreference -ExclusionPath 'C:\bz'
Add-MpPreference -ExclusionPath 'C:\path\to\your\repo\.dx'
```

Use the path from `--output_user_root` if you chose another one.

## C/C++ toolchain

The default C/C++ toolchain needs no Visual Studio install.
