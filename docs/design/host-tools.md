# Host tools design

This page fixes how build actions, tests and launchers get a shell and POSIX tools. Conversions follow it.

## PATH

- An action or test never puts a host directory on `PATH`. `/usr/bin`, `/bin`, `/usr/local/bin`, the inherited `$PATH` and the Windows system root (`C:\Windows`, `System32`, `%SystemRoot%`) are host directories.
- `PATH` holds only directories of declared inputs.
- Xcode and the Apple SDK cannot be redistributed. `apple/private/tools/ops/src/xcode.rs` is the one file that names the paths of the macOS programs, such as `/usr/bin/xcrun`. Tools and tests take them from there. `DEVELOPER_DIR` comes from the configured `xcode_version`, never from `PATH`.
- An action that needs no program from `PATH` sets `PATH=/dx_no_path`.
- No action sets `use_default_shell_env = True`.

## Shell

- These rules bind the code of rules_dx. `shell_binary` and `shell_test` run the scripts of users: with the shell that the `#!` line names on Linux and macOS, and with the bash of `core/msys2` on Windows.
- rules_dx pins no shell for its own actions.
- rules_dx writes no shell scripts for its actions, tests or launchers. This covers `run_shell`, `genrule` `cmd`, `sh_test`, `sh_binary` and files with a `#!` shell line.
- Logic that needs more than one command is a Rust binary in `cli/` or a Starlark rule with one `ctx.actions.run` per program.
- An upstream program may start `/bin/sh` itself, through a `#!/bin/sh` line or `system()`. That is the only host program an action may reach. Windows actions reach none.
- An upstream script that needs `bash` is replaced by a native program under the same file name, placed first on `PATH`. `dx` is the model: it runs as each `conda-ocaml-*` program name the OCaml compiler calls.

## Helpers found by name

- A helper an upstream tool finds on `PATH` is a quality-runner `path_tools` entry `(name, binary)`. `_buf_format_context` in `core/quality/families/protobuf.bzl` is the model: buf format's `diff` runs `buf_diff`, a small binary of its own, so an edit to dx does not rerun buf format.
- A helper an upstream tool starts by a fixed program name is a `ctx.actions.symlink` of dx under that name, plus a `tool_for` arm in `cli/cli/src/multicall.rs`. `cc_drivers` in `ocaml/private/toolchain/ocaml.bzl` is the model. Keep the names few: Bazel on Windows without symlinks copies dx once per name.
- A helper that dx itself is linked or built through, such as the Rust MSVC linker in `rust/private/defs.bzl`, is its own small binary, never a dx subcommand.
- Every other helper is `dx <subcommand>` from `ctx.actions.run`, or a `dx_subcommand` launcher from `cli/launcher/defs.bzl`.

## Coreutils

- The pinned coreutils is the uutils multicall binary. `core/coreutils/pins.json` holds one cell per host: Linux, macOS and Windows on x86_64 and arm64, each with a `sha256`.
- The toolchain type is `//core/coreutils:toolchain_type`. Toolchains resolve for the execution platform.
- `coreutils(ctx)` from `//core/coreutils:defs.bzl` returns `binary`, `files` and `path`. A rule adds `files` to its inputs and sets `PATH` to `path`.
- `path` is a directory of applets. `COREUTILS_APPLETS` in `core/coreutils/defs.bzl` is the only list of them. Add an applet there when an upstream script needs it.
- Coreutils serves upstream `/bin/sh` scripts only. rules_dx code never calls an applet to do work it can do in Rust or Starlark.
- Starlark cannot copy a file; a rule that needs a real copy calls `coreutils_copy`.
- `grep`, `sed`, `awk`, `tar`, `gzip`, `find` and `xargs` are not coreutils and are not pinned. Code that needs them is rewritten in Rust.

## Git

- `//core/git` is the Git of every action and test: built from the pinned source on Linux and macOS, and PortableGit on Windows. `//core/git:files` lists all of its files.
- A Rust test gets it from `//cli/test_git`. A program under test that starts `git` by name gets the `PATH` of `dx_test_git::path_with_git`.
- The source build has no HTTP, no `git daemon` and no command written in Perl, Python or shell.
- `.bazelrc` hides the machine's Git from the sandbox on Linux and macOS.

## Actions

- An action runs the real program, not a launcher. The rule names the program by its path in the tool tree and lists the tree as inputs.
- A rule exposes the program through a provider. `OtpToolInfo` in `erlang/private/providers.bzl` is the model: `program` is the exec path and `files` is the tree.
- Environment variables an upstream program needs are set in Starlark `env`, never by a wrapper script.
- A program that needs an absolute path it cannot compute gets it from a Rust driver, not from `$(cd ... && pwd)`.

## Launchers

- A launcher is what `bazel run`, `bazel test` and `dx` start. It is the native launcher from `//cli/launcher` plus a `.launch` descriptor, on every platform.
- No rule writes a `#!/usr/bin/env bash` launcher.
- Apple launchers start dx-runtime with `env=DX_RUNTIME_TOOL` set to `apple_ops` and with `env=DX_XCODE_VERSION`; the helper finds that Xcode itself.
- The exec-config xctestrun hooks `claim_test_simulator`, `create_test_simulator`, `delete_test_simulator`, `release_test_simulator` and `apple_post_action` are `dx_subcommand` launchers.
- A descriptor line that is missing is added to `cli/launcher/src/launch.rs` with a test. It is not worked around in shell.

## Tests

- A test that reads files is a `rust_test` that resolves them through runfiles, or a `starlark_test` with `file_checks`.
- A test that runs a tool is a `rust_test` that starts the tool by its runfiles path with an empty `PATH`.
- No `shell_test` or `sh_test` where a `rust_test` can do the work. No `genrule` that calls `bash`, `grep`, `tar`, `dirname` or `env`.

## Archives

- Code writes and reads tar and zip archives with `cli/archive`: sorted entries, zero mtime, uid and gid 0, fixed modes.
- No code starts `tar`, `gzip`, `zip` or `unzip` from `PATH`.

## Repository rules

- A repository rule runs only programs it downloaded by `sha256` or programs of the Bazel distribution.
- `rctx.which` is used only to find a system SDK that cannot be redistributed, such as Xcode or MSVC.

## What stays on the host

A build, a test or `dx` takes only Bazel, the kernel and these rows from the machine. A new host dependency needs a row here, with the reason.

| What                                                        | Hosts          | Used by                                                                                          | Why it stays                                                                                                                        |
| ----------------------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| glibc                                                       | Linux          | Downloaded programs, such as GHC, Swift and Erlang                                               | A program finds its loader at a fixed system path. The language READMEs give the lowest version.                                    |
| The Visual C++ runtime                                      | Windows        | Erlang                                                                                           | The upstream build of OTP does not hold it.                                                                                         |
| `/bin/sh`, `bash` and the programs of `/bin` and `/usr/bin` | Linux, macOS   | Genrules, `run_shell` actions and scripts of upstream rules, and `shell_binary` and `shell_test` | rules_dx pins no shell for them. "Conversion order" removes the uses in rules_dx.                                                   |
| The programs of the Windows system directories              | Windows        | Upstream rules that call `cmd` or PowerShell                                                     | They are part of Windows.                                                                                                           |
| Xcode and macOS programs such as `codesign`                 | macOS          | Apple rules, signing and their tests                                                             | Apple does not allow redistribution.                                                                                                |
| The `en_US.UTF-8` locale                                    | macOS          | npm extraction, packaging and Java compiles of upstream rules                                    | Every macOS has it.                                                                                                                 |
| `JAVA_HOME`, else `java` on `PATH`                          | All            | Coursier, for a `maven.install` with no lock file and for a repin                                | A repository rule gets no toolchain. No action uses this Java.                                                                      |
| An installed clang                                          | Linux, Windows | rules_cuda, when it writes its toolchain repository                                              | Only `--@rules_cuda//cuda:compiler=clang` uses it, and rules_dx CUDA targets refuse that setting.                                   |
| `git`                                                       | Linux, macOS   | `dx`                                                                                             | `dx` works on the user's checkout, with the user's Git. On Windows it uses the PortableGit pinned in `core/portable_git/pins.json`. |
| `df`, `ps`, `awk`, `mkfifo` and similar programs            | Linux, macOS   | Tests of the scripts in `tools/ci`                                                               | The scripts run on a CI machine without Bazel.                                                                                      |

## Checks

- Each converted rule has a test that fails when a host directory returns to its `PATH`.
- An evidence run with `relocate` fails when the user name, home directory, locale, time zone, temp directory, `JAVA_HOME` or the path of a host tool found through `PATH` reaches an action key in its scope. `docs/design/test-guards.md` describes it.
- `//core/coreutils:applet_probe_test` runs one applet by name with only the applet directory on `PATH`.

## Conversion order

1. Actions that set a host `PATH`.
2. Rule-written bash launchers.
3. `run_shell` actions and `genrule` commands.
4. `sh_test` targets and shell test helpers.
5. Rust code that starts host programs by name.
   GitHub action logic that must run without Bazel is a node24 JavaScript action tested with `//core/env:node`.
