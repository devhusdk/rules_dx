# `dx upgrade`

Use `dx upgrade` to move your workspace to another rules_dx version, newer or older. It only checks until you add `--apply`.

```sh
dx upgrade
dx upgrade --apply
dx upgrade --to 2.0.0
dx upgrade --to 1.2.0 --apply
```

## Usage

```text
dx upgrade [--apply] [--to <version>]
```

## Flags

| Flag                                                                                   | What it does                                                                 |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `--to <version>`                                                                       | Version to pin. Default: the newest stable `rules_dx` in the Bazel registry. |
| `--apply`                                                                              | Writes the changes.                                                          |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                       |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                      |

It takes no scope. If the registry can't be read, pass `--to`.

## What `--apply` changes

- The `rules_dx` version in your root `MODULE.bazel` (it must be a literal such as `version = "1.2.3"`, not in an `include()`d file), and `MODULE.bazel.lock` if you have one. The `archive_override` that `dx init` wrote moves with it.
- The rules_dx pin in `.github/workflows/ci.yml`, a `devhusdk/` Bazel in `.bazelversion` that is older, the dx block in `AGENTS.md`, and the `.dx/bazelrc` preset and `.dx/.gitattributes`.
- Missing dx entries in your hooks files, the `AGENTS.md` import in `CLAUDE.md`, and the editor files in `.cache/dx/ide/`.

It creates no `AGENTS.md`, `CLAUDE.md` or `ci.yml`, and leaves `.bazelrc` alone. When you go to another version, dx builds that version's `dx` and lets it write the files. If you interrupt an apply, run it again.

## Config overrides

If a tool's base config changed, you see one line per tool:

```text
<tool>: base changed|added|removed (.cache/dx/config/<dir>/base.<ext>)
```

Your files from `dx config override <tool>` get the change by a three-way merge. If that fails you get `upgrade_failed: pinned <to> but <problem>`:

- A conflict leaves `<<<<<<< your file` markers. Resolve them.
- `base <sha> not in history` means you changed the version in `MODULE.bazel` by hand, so the old base is gone. Compare with `dx config diff <tool>`.

## Output

The check prints what `--apply` would change and exits `1`, or prints `upgrade current: <to>`:

```text
MODULE.bazel: rules_dx <old> -> <to>
<path>: refresh
then: bazel mod deps --lockfile_mode=update
dx: upgrade_pending: pin <old> can move to <to>
next: run `dx upgrade --to <to> --apply`.
```

For another version, files are listed as `refreshed by rules_dx <to>`, since this binary can't compare them.

`--apply` prints `pinned <to> (upgrade from <pin>)` and `wrote <path>` per file. A file dx can't parse is left alone with a note (`skipped_file` in JSON).

In JSON you get a `status` event named `pin`, or an `upgrade_pending` or `upgrade_failed` error. There are no reports.

## When it fails

- A refusal writes nothing: no single literal `bazel_dep` for `rules_dx`, a file that can't be refreshed, or no Bazel that matches the lock.
- If the lockfile update fails, `MODULE.bazel` and `MODULE.bazel.lock` are restored. An extension that locks a per-host entry also fails this way, and dx names it.
- A failure after the pin moved keeps the pin and prints `next: fix the error above and run dx upgrade --to <to> --apply`.

With a `MODULE.bazel.lock`, dx needs a Bazel that matches `.bazelversion`. It tries `bazel`, `$BAZELISK` and the other `bazel` and `bazelisk` on `PATH`. If none matches you see:

```text
dx: upgrade_failed: upgrade refused: the workspace pins Bazel <version>, but `bazel` is <other>; put Bazelisk on PATH as `bazel` (nothing was written)
```

Unset `USE_BAZEL_VERSION`, which makes Bazelisk ignore `.bazelversion`.

## Exit codes

| Code | Meaning                                                                                                                                                                                                              |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Moved, or already current.                                                                                                                                                                                           |
| `1`  | The pin can move (check), or the move was refused: a per-host lock entry, a `--registry` [not the repository's own](update.md#registries), no Bazel that matches `.bazelversion`, or an override that did not merge. |
| `2`  | Usage error.                                                                                                                                                                                                         |
| `36` | A file could not be read or written, Bazel or the new `dx` could not build or start, or there's no `--to` and the registry can't be read.                                                                            |
