# Offline bundle

Use an offline bundle to set up Bazel and the security advisory data on a host with no network access.

The `offline_bundle` macro builds the bundle on a connected machine. A macro is a Bazel function you call in a `BUILD.bazel` file to declare targets. The `bootstrap_offline` tool installs Bazel from the bundle on the offline host. It can also copy advisory data that `dx security` or `dx license` fetched on a connected machine. It is not a `dx` command.

```sh
bazel build //:offline_demo
dx security
bazel run @rules_dx//deploy:bootstrap_offline -- --bundle "$PWD/bazel-bin/offline_demo"
bazel run @rules_dx//deploy:bootstrap_offline -- --bundle /media/usb/offline_demo --advisory /media/usb/2026-01-01 --install-dir ~/bin --workspace "$PWD"
```

Give absolute paths, because `bazel run` starts the tool in another directory.

## Macro

```text
load("@rules_dx//deploy:defs.bzl", "offline_bundle")

offline_bundle(
    name = "offline_demo",
    launchers = [":demo/bazelisk-linux-amd64"],
)
```

| Attribute   | What it does                                                                                                                                                                                                           |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `name`      | Bundle target and tree directory.                                                                                                                                                                                      |
| `launchers` | Bazelisk labels, named `bazelisk-darwin-amd64`, `bazelisk-darwin-arm64`, `bazelisk-linux-amd64`, `bazelisk-linux-arm64`, `bazelisk-windows-amd64.exe` or `bazelisk-windows-arm64.exe`. Ship every host you install on. |

## Output tree

Read the bundle from `bazel-bin/<pkg>/<name>/`:

```text
<name>/bazelisk/<launcher>
<name>/bazelisk/SHA256SUMS
```

`SHA256SUMS` lists `<sha256>  <file>`.

## Advisory data

The bundle holds no advisory data. To carry it to the offline host:

1. On a connected machine, run `dx security` in the workspace. It downloads the current data into `.cache/dx/advisory/<YYYY-MM-DD>/`. See [Advisory Data](audit.md#advisory-data).
2. Copy that day directory to the offline host next to the bundle.
3. Pass it with `--advisory`.

On the offline host, `dx security --offline` uses the newest day on disk.

## `bootstrap_offline`

```text
bootstrap_offline --bundle DIR [--advisory DIR] [--install-dir DIR] [--workspace DIR]
```

| Flag                | What it does                                                                                                                                           |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--bundle DIR`      | Bundle tree. Required.                                                                                                                                 |
| `--advisory DIR`    | A fetched `.cache/dx/advisory/<YYYY-MM-DD>` directory. Copied whole to the same path under the workspace.                                              |
| `--install-dir DIR` | Where `bazel` (`bazel.exe` on Windows) is installed. Default `$HOME/.local/bin`, or `%USERPROFILE%\.local\bin`. Required when neither variable is set. |
| `--workspace DIR`   | Workspace that receives `.cache/dx/advisory`. Pass it under `bazel run`. Default the current directory.                                                                         |
| `-h`, `--help`      | Prints the usage line and exits `0`.                                                                                                                   |

It checks `bazelisk/SHA256SUMS`, installs the launcher for the host, and copies the `--advisory` day when given.

It prints `bootstrap-offline:` lines on stdout: the installed launcher with its sha256, the copied advisory day when `--advisory` is given, and a note that the first Bazel module fetch still needs the network. Run [`dx fetch`](fetch.md) once while online; after that `dx build --offline` and `dx test --offline` need no network.

## Exit codes

| Code | Meaning                                                                                                                             |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success, or `--help`.                                                                                                               |
| `1`  | Refusal or bad argument. stderr has `bootstrap-offline: <reason>`, and the usage line after a bad argument; nothing goes to stdout. |

Refusals:

- Missing `--bundle`, a bundle directory that does not exist, or a bundle without `bazelisk/`.
- Unsupported host, or no launcher for the host.
- A missing `bazelisk/SHA256SUMS`, a manifest that names a missing file or no files, a manifest that does not pin the host launcher, or a checksum mismatch.
- An install directory that cannot be created or written.
- An `--advisory` directory that does not exist or is not named `YYYY-MM-DD`. Nothing is installed.
- Advisory data that holds a symlink or another entry that is not a file or directory. Bazel is already installed by then.
