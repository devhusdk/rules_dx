# `dx remove`

Use `dx remove` to stop using a package. It takes it out of your manifest, such as `Cargo.toml`, and refreshes the lock file.

```sh
dx remove --apply crates:anyhow
dx remove --apply web:vitest
dx remove --apply go:github.com/google/go-cmp
```

The part before `:` is the [dependency set](dependency-sets.md). To remove every package no target uses, run [`dx update --apply --prune`](update.md#prune).

## Usage

```text
dx remove [--apply] [--offline] <set:package>
```

Without `--apply`, dx lists the manifests that declare the package and exits `1`.

The package is removed from every group of every manifest in the set; comments, formatting and, where the lock tool allows, other versions stay. dx doesn't look at your code, so remove the imports and run [`dx generate --apply`](generate.md). If dx can't edit a manifest safely (such as in a `bazel` set), it asks you to do it by hand. If the lock tool fails, the edit stays, the lock is restored and dx prints what to run next.

## Flags

| Flag                                                                                   | What it does                                                                |
| -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `--apply`                                                                              | Writes the manifests and refreshes the lock.                                |
| `--offline`                                                                            | No network. With `--apply`, fails before writing if the lock tool needs it. |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                      |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                     |

## Scopes

One `set:package`, without a version.

## Output

```text
dx: removed crates:anyhow from Cargo.toml and refreshed crates via `cargo update --workspace` automatically (resolver-owned)
```

Without `--apply`:

```text
dx: package_edit_failed: remove pending: crates:anyhow is declared in Cargo.toml
next: run `dx remove crates:anyhow --apply`.
```

JSON has a `remove_declared` notice or an `error` (`package_edit_failed`, `offline_required`, or `update_failed` if the lock tool failed). There are no reports.

## Exit codes

| Code | Meaning                                                                                                     |
| ---- | ----------------------------------------------------------------------------------------------------------- |
| `0`  | Removed, and the lock refreshed.                                                                            |
| `1`  | Without `--apply`, the package is still there. No manifest declares it, or an edit or the lock tool failed. |
| `2`  | Usage error, including an unknown set.                                                                      |
| `36` | dx found the lock tool but could not start it.                                                              |
