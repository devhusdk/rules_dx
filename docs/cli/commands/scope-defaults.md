# Scope defaults

Use this page to see which targets a dx command runs on when you name none, and how to narrow it.

A scope tells a command what to work on. It is a Bazel label such as `//cli:dx`, a pattern such as `//cli/...` for every target under `cli/`, a file or directory, or the `--here` flag. A target is one buildable unit, such as a library, a binary or a test.

```sh
dx lint --here
dx build //cli/...
dx test //pkg/...
```

## Defaults by command

| Command                                                                                                              | No scope means                                                                                                                                                                           |
| -------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `check`, `security`, `license` | `//...`.                                                                                                                                                                                 |
| `generate`                                                                                                           | The whole repo.                                                                                                                                                                          |
| `docs`                                                                                                               | The docs sites and API docs under `//...`.                                                                                                                                               |
| `update`                                                                                                             | Every set. Or pass `set`, `set:package`, a lock file, a label, or a path. A label or path selects the sets its targets use. `<set:package> <version>` takes one package and one version. |
| `run`                                                                                                                | The only executable target in the repo. If there are several, dx lists up to 10 to pick from.                                                                                            |
| `sync`                                                                                                               | Everything `dx sync` selects for the repo. Or pass exactly one label.                                                                                                                    |
| `deploy`                                                                                                             | A usage error. Pass one label, or one pattern without `--apply` to dry run every release deployment in it.                                                                               |
| `watch`                                                                                                              | A command to watch is required. Its own default applies.                                                                                                                                 |
| `init`                                                                                                               | The current directory. Or pass one directory.                                                                                                                                            |
| `completion`                                                                                                         | A usage error. Pass one shell.                                                                                                                                                           |
| `clean`, `config`, `explain`, `lock`, `status`, `upgrade`, `worktree`                                                | These take no scopes.                                                                                                                                                                    |

## Scope shapes

- Labels and patterns: `//...`, `//pkg:target`. Only `dx run` accepts `@repo//...`.
- Files and directories: workspace-relative paths. A file resolves to the rules in its own package that use it, not to rules in other packages. `check`, `lint`, `typecheck` and `format` add the rules in that package that compile the same sources through another target, such as a `rust_test` with `crate` or a `go_test` with `embed`. A file that a `.bazelrc` flag names resolves to its owning targets only, and dx prints a `next:` line to run `dx check` to re-check everything that reads it. A directory becomes `//dir/...`. Paths with control characters are refused.
- `--here`: the current directory tree, as `//path/...` (`//...` at the root). Under `bazel run` it uses `BUILD_WORKING_DIRECTORY`. It does not combine with scopes. Accepted by `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, `license`, and `docs`. `dx watch` takes it when the command it watches does.

Targets that do not fit the target platform are skipped by `build`, `test`, `coverage`, `bench`, `fetch`, `lint`, `typecheck`, `format`, and `check`. Pass `-- --noskip_incompatible_explicit_targets` to fail on them. `dx run` skips them when you name several targets, and fails when you name only one.

## Errors

All exit `2` unless noted.

- A failed `bazel query`: `query_failed`. When a signal stopped the query or dx cannot read its output, the exit is `1`. When dx cannot read a path in the scope or write the file for the query, it is `36`. When Bazel itself broke, for example because it ran out of memory, dx keeps Bazel's code.
- A query that cannot start: `query_launch_failed`, exit `1`.
- `--plan-only` without a scope.
