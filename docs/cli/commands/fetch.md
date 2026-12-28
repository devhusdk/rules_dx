# `dx fetch`

Use `dx fetch` to download what your targets need while you are online, so you can build without a network later.

```sh
dx fetch //...
dx fetch --release //...
dx fetch --vendor //...
```

After that, `build`, `test`, `bench`, `run` and `fuzz` work with `--offline`. dx uses the same `.bazelrc` and build mode as `dx build`, so fetch with the mode you build with.

## Usage

```text
dx fetch [--vendor[=DIR]] [--here] [--debug|--release] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                         |
| -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `--vendor[=DIR]`                                                                       | Runs `bazel vendor` into `DIR` (default `vendor_src`). Add `common --vendor_dir=vendor_src` to `.bazelrc` to use it. |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                    |
| `--debug`, `--release`                                                                 | Fetches for that [build mode](build.md#build-modes).                                                                 |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                               |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                              |

## Scopes

Labels, patterns, files or directories; none means `//...`. See [Scope defaults](scope-defaults.md). Bazel options go after `--`.

## Offline builds

`--offline` passes `--repository_disable_download`, so a missing download fails the build.

To work on a machine without network, install Bazel by hand and run `dx fetch` while the machine is online.

`dx fetch` doesn't get the tools for `check`, `lint`, `typecheck`, `format` or `coverage`: run those once online first. `security`, `license` and `update` with `--offline` use the advisories and packages already on disk.

## Output

As in [`dx build`](build.md#output). There are no reports.

## Exit codes

| Code         | Meaning                                                                                      |
| ------------ | -------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                     |
| `1`          | Operational failure.                                                                         |
| `2`          | Usage, scope or owner error.                                                                 |
| `36`         | dx could not create its temporary files or lock the [worktree slot](worktree.md) it runs in. |
| Bazel's code | Bazel failed.                                                                                |
