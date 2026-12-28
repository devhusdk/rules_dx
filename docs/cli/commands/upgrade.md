# `dx upgrade`

Use `dx upgrade` to move your workspace to another rules_dx version, newer or older. It checks by default; `--apply` writes.

It moves the `rules_dx` dependency and its release `archive_override` in `MODULE.bazel`, then refreshes the `AGENTS.md` block and the other existing dx files.

```sh
dx upgrade
dx upgrade --to 2.0.0
dx upgrade --to 2.0.0 --apply
dx upgrade --to 1.2.0 --apply
dx upgrade --to 2.0.0 --apply --output json
```

## Usage

```text
dx upgrade [--apply] [--to <version>]
```

## Flags

| Flag                             | What it does                                                                    |
| -------------------------------- | ------------------------------------------------------------------------------- |
| `--to <version>`                 | Version to pin. Defaults to the newest stable `rules_dx` in the Bazel registry. |
| `--apply`                        | Write the changes instead of showing them.                                      |
| `-o, --output text\|json`        | Choose the output format.                                                       |
| `--workspace <dir>`              | Use this workspace directory.                                                   |
| `-q, --quiet`                    | Hide summaries.                                                                 |
| `-v, --verbose`                  | Show more logs.                                                                 |
| `--color auto\|always\|never`    | Set color output.                                                               |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                      |

## Scopes

None. A scope is a usage error.

Without `--to`, `dx upgrade` reads `modules/rules_dx/metadata.json` from the registry and uses its newest stable version, so the check prints `pin <old> can move to <new>` with the `--apply` command. If the registry cannot be read it fails with `cannot find the newest rules_dx: <cause>`, and you pass `--to`.

## What `--apply` writes

1. The `rules_dx` `bazel_dep` version in the root `MODULE.bazel`. It must be a plain string, such as `version = "1.2.3"`. The dep may span several lines. A dep in an `include()`d file is refused and nothing is written. The [`archive_override` that `dx init` wrote](init.md#where-rules_dx-comes-from) moves to the `--to` release with it.
2. `MODULE.bazel.lock`, through `bazel mod deps --lockfile_mode=update`. Skipped when absent. When an extension locks an entry other than `general`, so the lock would differ per host, `dx upgrade` names the extension, restores both files and exits `1`.
3. When `--to` differs from this `dx`, it builds the `--to` binary with `bazel build @rules_dx//dx/launch:dx`. Then `bazel run @rules_dx//dx/launch:dx -- upgrade --to <to> --apply` writes the rest, and this `dx` returns its exit code.
4. The `uses:` pin in an existing `.github/workflows/ci.yml`. The caller carries no version input.
5. The version in an existing `.bazelversion`, when it is an older `devhusdk/` version. Any other version stays, also a newer `devhusdk/` one.
6. The dx block of an existing `AGENTS.md`.
7. A stale `.dx/bazelrc` preset or `.dx/.gitattributes`. `.bazelrc` is untouched.
8. Missing dx entries in existing hooks files, and the `AGENTS.md` import in an existing `CLAUDE.md`.
9. An existing `MODULE.bazel.lock` again, with the Bazel that the refreshed `.bazelversion` names.
10. Editor files in `.cache/dx/ide/`. A failed refresh prints one `ide_refresh_failed` warning and keeps the exit code.

Steps 1 and 2 are skipped when `rules_dx` is already at `--to`. Step 9 always runs, so when you stop `dx upgrade --apply`, run it again to finish the lock. No step creates a launcher, `AGENTS.md`, `CLAUDE.md`, `.vscode/settings.json` or `ci.yml`.

## Output

The check prints `upgrade current: <to>` and exits `0` when the pin and `rules_dx` are at `--to`. Otherwise it changes nothing and exits `1`. It prints what `--apply` would change, in this order:

```text
MODULE.bazel: rules_dx <old> -> <to>
<path>: refresh
<path>: refreshed by rules_dx <to>
then: bazel mod deps --lockfile_mode=update
```

The `MODULE.bazel` line appears only when `MODULE.bazel` would change. The `then:` line appears only when `MODULE.bazel` would change, or when a file would and there is a `MODULE.bazel.lock`.

`<path>: refresh` names a stale file when this binary is `<to>`. When `--to` is another version, that version's binary writes the files and this one cannot compare them, so it lists every existing file the refresh may rewrite as `refreshed by rules_dx <to>`, and the check stays pending.

Then:

```text
dx: upgrade_pending: pin <pin> can move to <to>
next: run `dx upgrade --to <to> --apply`.
```

When the pin is already `<to>`, the message is `rules_dx in MODULE.bazel can move to <to>` if `MODULE.bazel` still differs, else `pin <to> has stale files`. In JSON, the listed lines join the `upgrade_pending` message, separated by `; `.

`--apply` prints `pinned <to> (upgrade from <pin>)`, or `pinned <to> (upgrade current)` on a rerun, then `wrote <path>` for each changed file. During a handoff it prints only `wrote <path>` lines. Then one line per tool whose base file under `.cache/dx/config/` changed:

```text
<tool>: base changed|added|removed (.cache/dx/config/<dir>/base.<ext>)
```

A root file made by `dx config override <tool>` gets the base change through a three-way merge of your file, the old base named in its `dx: override of base <sha>` comment, and the new base. The comment then names the new base. `dx` keeps a copy of old bases under `.cache/dx/override-bases/`, so a rerun can still merge.

An override that is not merged fails the upgrade with `upgrade_failed` after every other write:

```text
dx: upgrade_failed: pinned <to> but <problem>
```

- A conflict leaves `<<<<<<< your file` markers in the file. Resolve them.
- `<file>: base <sha> not in history; compare with dx config diff <tool>` means the old base is gone. The file is left alone. This happens when you change the version in `MODULE.bazel` by hand, so use `dx upgrade` instead.
- A file that cannot be read or written is named with the cause.

A file that `dx upgrade` cannot read or parse is not refreshed. It prints a note that names the file (a `skipped_file` notice in JSON).

Refusals write nothing and emit `upgrade_failed`: no single `bazel_dep(name = "rules_dx", ...)` with a literal version, a file that cannot be refreshed, or a `MODULE.bazel.lock` with no matching Bazel. If the lockfile refresh fails, `MODULE.bazel` and `MODULE.bazel.lock` are restored. If a file cannot be restored, the error lists what is still changed and the `git checkout` command that restores it.

If the `--to` binary cannot build or start, or is killed, the error says that `MODULE.bazel` is at `<to>` and gives the command that finishes the upgrade.

A failure after the pin lands keeps the pin:

```text
dx: upgrade_failed: pinned <to> but <step> not refreshed: <error>
next: fix the error above and run `dx upgrade --to <to> --apply`.
```

With a `MODULE.bazel.lock`, every step that starts Bazel uses one that matches `.bazelversion`. `dx upgrade` asks each for its version before it runs one: `bazel`, then `$BAZELISK`, then every other `bazel` and `bazelisk` on `PATH`. It asks before step 1, and again in step 9.

| `.bazelversion`                              | Bazel that matches                           |
| -------------------------------------------- | -------------------------------------------- |
| `8.4.0`, `devhusdk/9.4.0-dx14`               | That version.                                |
| `8.x`, `8.4.x`                               | Any version that starts with `8.` or `8.4.`. |
| `latest`, `last_green`, a commit, or no file | `bazel`, without a check.                    |

When none matches, the lock keeps its bytes and the error names both versions. Before step 1 nothing is written:

```text
dx: upgrade_failed: upgrade refused: the workspace pins Bazel <version>, but `bazel` is <other>; put Bazelisk on PATH as `bazel` (nothing was written)
```

In step 9 the pin stays:

```text
dx: upgrade_failed: pinned <to> but MODULE.bazel.lock not refreshed: the workspace pins Bazel <version>, but `bazel` is <other>; put Bazelisk on PATH as `bazel`
```

`USE_BAZEL_VERSION` makes Bazelisk ignore `.bazelversion`. When it is set, the error tells you to unset it.

When the refresh itself fails, `MODULE.bazel.lock` is restored.

`dx upgrade` writes no reports.

JSON streams `command_started`, one `status` event named `pin` (severity `info`, hint `dx status`), then `command_finished`. A refusal emits `upgrade_failed` instead of `pin`. A pending upgrade emits `upgrade_pending`.

## Exit codes

| Code | Meaning                                                                                                                                                                                                                                                                   |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Moved, or already current.                                                                                                                                                                                                                                                |
| `1`  | The pin can move (check), or the move was refused, including a `MODULE.bazel.lock` with an entry other than `general`, a `--registry` that is [not the repository's own](update.md#registries), no Bazel that matches `.bazelversion`, or an override that is not merged. |
| `2`  | Usage error.                                                                                                                                                                                                                                                              |
| `36` | A file could not be read or written, Bazel or the `--to` binary could not build or start, or no `--to` when the registry cannot be read.                                                                                                                                  |
