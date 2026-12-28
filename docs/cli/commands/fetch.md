# `dx fetch`

Use `dx fetch` to download everything your targets need while you are online, so you can build and test later without a network.

```sh
dx fetch //...
dx fetch --vendor //...
```

A _target_ is one thing Bazel can build or test. A _repository_ is a dependency Bazel downloads, such as a toolchain or a crate. Bazel keeps downloaded repositories in its _repository cache_.

`dx fetch` runs `bazel fetch` with the same `.bazelrc`, cache settings and build mode as `dx build`. The repositories land in the repository cache. Afterwards, `dx build`, `dx test`, `dx bench`, `dx run` and `dx fuzz` with `--offline` use only that cache, with no network.

## Usage

```text
dx fetch [--vendor[=DIR]] [--here] [--debug|--release] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                           | What it does                                                                  |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `--vendor[=DIR]`                                               | Run `bazel vendor` into `DIR` instead of `bazel fetch`. Default `vendor_src`. |
| `--here`                                                       | Use the current directory tree.                                               |
| `--debug`                                                      | Fetch for the `dx_build_debug` build mode.                                    |
| `--release`                                                    | Fetch for the `dx_build_release` build mode. No flag uses `dx_build_dev`.     |
| `-o, --output text\|json`                                      | Choose the output format.                                                     |
| `--workspace`, `-q`, `-v`, `--color`, `--bazel-startup-option` | Global flags.                                                                 |

Fetch with the build mode you build with. A repository only a release build needs is not fetched by `dx fetch`.

To build from a vendor directory, add `common --vendor_dir=vendor_src` to `.bazelrc`.

## Scopes

No scope means `//...`. Pass labels, patterns, files, or directories. A file fetches for its owning targets.

`--here` does not combine with scopes. See [Scope defaults](scope-defaults.md).

Args after `--` go to Bazel. Bazel startup options after `--` exit `2`.

## Offline builds

To work on a machine without network, install Bazel by hand. Run `dx fetch` while the machine is online.

`--offline` passes `--repository_disable_download` to Bazel and to the queries that resolve the scope. A repository missing from the cache then fails the build instead of downloading.

`dx fetch` does not download the tools of `dx check`, `dx lint`, `dx typecheck`, `dx format` and `dx coverage`. Run the command once online. After that, it runs with `--offline`.

`security`, `license` and `update` also take `--offline`. They then use the advisories and packages already on disk.

## Output

Output is the same as `dx build`: Bazel's output, the process and action summary on stderr, and one `dx: build failure:` line per failure. JSON streams `command_started`, a `build_failure` event per failure and `command_finished`.

`dx fetch` writes no reports.

## Exit codes

| Code         | Meaning                                                        |
| ------------ | -------------------------------------------------------------- |
| `0`          | Success.                                                       |
| `1`          | Operational failure.                                           |
| `2`          | Usage, scope, or owner error.                                  |
| `36`         | dx could not lock the [worktree slot](worktree.md) it runs in. |
| Bazel's code | Bazel failed.                                                  |
