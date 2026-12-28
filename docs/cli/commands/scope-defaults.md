# Scope defaults

Use this page to see what a command runs on when you name nothing, and how to narrow it.

```sh
dx lint --here
dx build //cli/...
dx test //pkg/...
```

A scope is a label (`//cli:dx`), a pattern (`//cli/...`), a file, a directory, or `--here`.

## Defaults by command

| Command                                                                                                              | No scope means                                                                                                                                        |
| -------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `check`, `security`, `license` | `//...`.                                                                                                                                              |
| `generate`                                                                                                           | The whole repo.                                                                                                                                       |
| `docs`                                                                                                               | The docs sites and API docs under `//...`.                                                                                                            |
| `update`                                                                                                             | Every set. Or pass `set`, `set:package` (with a version if you like), a lock file, a label or a path; a label or path picks the sets its targets use. |
| `run`                                                                                                                | The only executable target. With several, dx lists them.                                                                                              |
| `sync`                                                                                                               | Everything it can select. Or pass one label.                                                                                                          |
| `deploy`                                                                                                             | A usage error. Pass one label, or a pattern without `--apply`.                                                                                        |
| `watch`                                                                                                              | You must name a command; its default applies.                                                                                                         |
| `init`                                                                                                               | The current directory. Or pass one directory.                                                                                                         |
| `completion`                                                                                                         | A usage error. Pass one shell.                                                                                                                        |
| `clean`, `config`, `status`, `upgrade`, `worktree`                                                                   | Take no scopes.                                                                                                                                       |

## Scope shapes

- **Labels and patterns:** `//...`, `//pkg:target`. Only `dx run` accepts `@repo//...`.
- **Files and directories:** workspace-relative. A directory becomes `//dir/...`. A file resolves to the rules in its own package that use it. `check`, `lint`, `typecheck` and `format` also add rules there that compile the same sources, such as a `rust_test` with `crate`. A file that a `.bazelrc` flag names prints a `next:` line to run `dx check`.
- **`--here`:** the current directory tree, not combined with scopes. Works with `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, `license`, `docs`, and `watch` when the watched command takes it.

Targets that don't fit the platform are skipped; pass `-- --noskip_incompatible_explicit_targets` to fail instead. `dx run` skips them only when you name several.

## Errors

A failed `bazel query` is `query_failed`, exit `2`. It is `1` if a signal stopped it or its output can't be read, `36` if dx can't read a scope path or write its query file, and Bazel's code if Bazel itself broke. A query that can't start is `query_launch_failed`, exit `1`. `--plan-only` without a scope is exit `2`.
