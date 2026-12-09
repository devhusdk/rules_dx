# `dx lock`

Use `dx lock` to bring `MODULE.bazel.lock` up to date, or to fail CI when it is stale.

```sh
dx lock
dx lock --check
dx lock --check --output json
```

`MODULE.bazel.lock` records which versions of your Bazel modules the build uses. It goes stale when `MODULE.bazel` changes.

## Usage

```text
dx lock [--check]
```

`dx lock` runs `bazel mod deps --lockfile_mode=update` and keeps the refreshed file. `dx lock --check` runs `bazel mod deps --lockfile_mode=error`, never writes, and exits `1` when the lock is stale.

## Flags

| Flag | What it does |
| --- | --- |
| `--check` | Only check: exit `1` if the lock is stale; never write. |
| `-o, --output text\|json` | Choose the output format. |
| `--workspace <dir>` | Use this workspace directory. |
| `-q, --quiet` | Hide summaries. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--build-slots <auto\|n\|off>` | Set build slots: `auto`, a count, or `off`. |
| `--build-slots-wait <duration>` | Give up waiting for a build slot after this long. `0` fails at once. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

## Scopes

None. A scope is a usage error.

## Output

Text prints one line:

```text
dx lock: updated MODULE.bazel.lock
dx lock: MODULE.bazel.lock is current
```

JSON emits `command_started`, one `notice` with `path` set to `MODULE.bazel.lock`, then `command_finished`. The notice code is `lock_updated` or `lock_current`.

With `--check`, any non-zero Bazel exit emits a `lock_stale` error. That includes a stale lock, an error in `MODULE.bazel` and an unreachable registry. A missing lock emits `lock_missing`. A Bazel that cannot start or is stopped by a signal emits `lock_failed`. Without `--check`, any failed Bazel run emits `lock_failed`.

`dx lock` writes no reports.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | The lock is current, or `dx lock` updated it. |
| `1` | With `--check`, the lock is stale. There is no `MODULE.bazel.lock`. Bazel failed. |
| `2` | Usage error, including any scope or `--apply`. |
