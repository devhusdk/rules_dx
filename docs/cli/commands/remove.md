# `dx remove`

Use `dx remove` to stop using a package. It takes the package out of the file where your project lists its dependencies, such as `Cargo.toml` or `package.json`, and refreshes the lock file.

```sh
dx remove --apply crates:anyhow
dx remove --apply web:vitest
dx remove --apply go:github.com/google/go-cmp
```

The part before the first `:` is the [dependency set](dependency-sets.md): the name `MODULE.bazel` gives to one lock file and its manifests. The rest is the package. The command is the same in every language.

To remove every package that no target uses, run [`dx update --apply --prune`](update.md#prune-and-add-missing).

## Usage

```text
dx remove [--apply] [--offline] <set:package>
```

Without `--apply`, dx changes nothing. It prints the manifests that declare the package and exits `1`.

dx removes the package from every group of every manifest in the set. It keeps your comments and formatting. The other packages in the lock stay at their versions where the lock tool can keep them.

dx does not look at your code. Remove the imports yourself, then run [`dx generate --apply`](generate.md).

When dx cannot edit a manifest safely, it changes nothing and asks you to remove the package by hand. That includes the built-in sets, such as `bazel`.

When the lock tool fails, dx keeps the edit, puts the lock back, and prints the command to run next.

## Flags

| Flag                             | What it does                                                                                    |
| -------------------------------- | ----------------------------------------------------------------------------------------------- |
| `--apply`                        | Write the manifests and refresh the lock.                                                       |
| `--offline`                      | Use no network. With `--apply`, it fails before it writes when the lock tool needs the network. |
| `--workspace <dir>`              | Use this workspace directory.                                                                   |
| `-o, --output text\|json`        | Choose the output format.                                                                       |
| `-q, --quiet`                    | Hide summaries.                                                                                 |
| `-v, --verbose`                  | Show more logs.                                                                                 |
| `--color auto\|always\|never`    | Set color output.                                                                               |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                      |

## Scopes

One `set:package`. A set without a package, an unknown set and a version are usage errors.

## Output

Text prints one line:

```text
dx: removed crates:anyhow from Cargo.toml and refreshed crates via `dx update --apply crates` automatically (resolver-owned)
```

Without `--apply`, it prints the command that removes the package:

```text
dx: package_edit_failed: remove pending: crates:anyhow is declared in Cargo.toml
next: run `dx remove crates:anyhow --apply`.
```

JSON emits `command_started`, a `remove_declared` notice or an `error`, then `command_finished`. The error code is `package_edit_failed`, `offline_required`, or `update_failed` when the lock tool failed.

`dx remove` writes no reports.

## Exit codes

| Code | Meaning                                                                                                  |
| ---- | -------------------------------------------------------------------------------------------------------- |
| `0`  | dx removed the package and refreshed the lock.                                                           |
| `1`  | Without `--apply`, the package is still there. No manifest declares it. An edit or the lock tool failed. |
| `2`  | Usage error, including an unknown set.                                                                   |
| `36` | dx found the lock tool but could not start it.                                                           |
