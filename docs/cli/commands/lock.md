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

The lock records the registry of every module, so it must not depend on one machine. A registry counts as the repository's own when the root `.bazelrc`, or a file in the repository that it imports, sets it. `user.bazelrc` and imported files that git ignores do not count. If an outer repository ignores the whole workspace, only the ignore rules of the workspace itself decide.

A registry can also come from `~/.bazelrc`, the system `bazel.bazelrc`, a file in `BAZELRC`, `user.bazelrc` or the command line. Then these commands stop, leave `MODULE.bazel.lock` alone and name the file and line:

- `dx lock --apply`, also when `dx update --pr` runs it, before it runs Bazel.
- `dx generate --apply`, and the generate step of `dx check --apply` and `dx init --apply`, before that step runs Bazel.
- `dx init --apply`, before it refreshes the lock for a new `.bazelversion`. It puts `.bazelversion` back.
- `dx upgrade --apply`, before it writes a file.
- `dx update --apply`, before it refreshes the lock after it updated a set. The updated sets keep their changes.

No other command checks. `dx build`, `dx test` and plain `bazel build` can still write such a registry to the lock, unless `--lockfile_mode` is `error` or `off`.

To go on, list the registries this repository uses in its `.bazelrc`:

```text
common --registry=https://bcr.bazel.build
```

- Bazel asks the registries in order, and a registry from `~/.bazelrc` comes after yours. dx then writes the lock as usual. A module that none of your registries has still comes from the one in `~/.bazelrc`.
- A registry in the system file, or in a `user.bazelrc` imported above your `--registry` lines, comes before yours. Remove it there, or list the same registries first in the repository's `.bazelrc`.
- [`dx init --apply`](init.md#bazel-preset) adds this line when it adds the preset import and the repository sets no `--registry` of its own. No other command adds a registry.

## Flags

| Flag                             | What it does                                 |
| -------------------------------- | -------------------------------------------- |
| `--apply`                        | Update the lock instead of only checking it. |
| `-o, --output text\|json`        | Choose the output format.                    |
| `--workspace <dir>`              | Use this workspace directory.                |
| `-q, --quiet`                    | Hide summaries.                              |
| `-v, --verbose`                  | Show more logs.                              |
| `--color auto\|always\|never`    | Set color output.                            |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.   |

## Scopes

None. A scope is a usage error.

## Output

Text prints one line:

```text
dx lock: MODULE.bazel.lock is current
dx lock: updated MODULE.bazel.lock
```

JSON emits `command_started`, one `notice` with `path` set to `MODULE.bazel.lock`, then `command_finished`. The notice code is `lock_updated` or `lock_current`.

Without `--apply`, Bazel exit `48` emits a `lock_stale` error. That includes a stale lock and an error in `MODULE.bazel`. A missing lock emits `lock_missing`. Any other non-zero Bazel exit, such as a failed download or an unreachable registry, emits `lock_failed`, as does a Bazel that cannot start or is stopped by a signal. With `--apply`, any failed Bazel run emits `lock_failed`, as does a [registry from outside the workspace](#registries).

`dx lock` writes no reports.

## Exit codes

| Code | Meaning                                                                                                                          |
| ---- | -------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | The lock is current, or `--apply` updated it.                                                                                    |
| `1`  | Without `--apply`, the lock is stale. There is no `MODULE.bazel.lock`. Bazel failed. A `--registry` is not the repository's own. |
| `2`  | Usage error, including any scope.                                                                                                |
| `36` | dx could not lock the [worktree slot](worktree.md) it runs in.                                                                   |
