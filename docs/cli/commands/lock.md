# `dx lock`

Use `dx lock` to check that `MODULE.bazel.lock` is current, for example in CI. Add `--apply` to update it.

```sh
dx lock
dx lock --apply
dx lock --output json
```

`MODULE.bazel.lock` records which versions of your Bazel modules the build uses. It goes stale when `MODULE.bazel` changes.

## Usage

```text
dx lock [--apply]
```

`dx lock` runs `bazel mod deps --lockfile_mode=error`, never writes, and exits `1` when the lock is stale. `dx lock --apply` runs `bazel mod deps --lockfile_mode=update` and keeps the refreshed file.

### Registries

The lock records the registry of every module, so only registries set in the repository count: in the root `.bazelrc` or a file it imports. `user.bazelrc` and git-ignored files do not count.

If a registry comes from anywhere else (`~/.bazelrc`, the system `bazel.bazelrc`, `BAZELRC`, `user.bazelrc` or the command line), these commands stop, leave `MODULE.bazel.lock` alone and name the file and line:

- `dx lock --apply`, also when `dx update --pr` runs it, before it runs Bazel.
- `dx generate --apply`, and the generate step of `dx check --apply` and `dx init --apply`, before that step runs Bazel.
- `dx init --apply`, before it refreshes the lock for a new `.bazelversion`. It puts `.bazelversion` back.
- `dx upgrade --apply`, before it writes a file.
- `dx update --apply`, before it refreshes the lock after it updated a set. The updated sets keep their changes.

`dx build`, `dx test` and plain `bazel build` don't check, so they can still write such a registry to the lock unless `--lockfile_mode` is `error` or `off`.

To go on, list the registries this repository uses in its `.bazelrc`:

```text
common --registry=https://bcr.bazel.build
```

- Bazel asks registries in order, so one from `~/.bazelrc` comes after yours and dx writes the lock as usual.
- A registry in the system file, or in a `user.bazelrc` imported above your `--registry` lines, comes before yours. Remove it there, or list the same registries first in the repository's `.bazelrc`.
- [`dx init --apply`](init.md#bazel-preset) adds this line when it adds the preset import and the repository sets no `--registry` of its own. No other command adds a registry.

## Flags

| Flag                                                                                   | What it does                                 |
| -------------------------------------------------------------------------------------- | -------------------------------------------- |
| `--apply`                                                                              | Update the lock instead of only checking it. |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).       |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).      |

## Scopes

None. A scope is a usage error.

## Output

Text prints one line:

```text
dx lock: MODULE.bazel.lock is current
dx lock: updated MODULE.bazel.lock
```

JSON emits `command_started`, one `notice` with `path` set to `MODULE.bazel.lock`, then `command_finished`. The notice code is `lock_updated` or `lock_current`.

| Error          | When                                                                                                           |
| -------------- | -------------------------------------------------------------------------------------------------------------- |
| `lock_stale`   | Without `--apply`, the lock is out of date or `MODULE.bazel` has an error.                                     |
| `lock_missing` | Without `--apply`, there is no lock.                                                                           |
| `lock_failed`  | Bazel failed otherwise (such as an unreachable registry), or `--apply` met an [outside registry](#registries). |

`dx lock` writes no reports.

## Exit codes

| Code | Meaning                                                                                                                          |
| ---- | -------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | The lock is current, or `--apply` updated it.                                                                                    |
| `1`  | Without `--apply`, the lock is stale. There is no `MODULE.bazel.lock`. Bazel failed. A `--registry` is not the repository's own. |
| `2`  | Usage error, including any scope.                                                                                                |
| `36` | dx could not lock the [worktree slot](worktree.md) it runs in.                                                                   |
