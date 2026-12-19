# Scope defaults

Use this page to see which targets a dx command runs on when you name none, and how to narrow it.

A scope tells a command what to work on. It is a Bazel label such as `//cli:dx`, a pattern such as `//cli/...` for every target under `cli/`, a file or directory, or the `--here` flag. A target is one buildable unit, such as a library, a binary or a test.

```sh
dx lint --here
dx build //cli/...
dx test //pkg/...
```

## Defaults by command

| Command | No scope means |
| --- | --- |
| `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `check`, `security`, `license` | `//...`. |
| `generate` | The whole repo. |
| `docs` | The docs sites, shards, and API trees under `//...`. |
| `update` | Every set. Or pass `set`, `set:package`, a label, or a path. `<set:package> <version>` takes one package and one version. |
| `run` | A runnable scope. With none, dx runs the only executable target in the repo, or lists up to 10 to pick from. |
| `deploy` | Exactly one main-workspace label. |
| `watch` | A watchable command plus its scopes. |
| `init` | An optional directory. |
| `completion` | Exactly one shell. |
| `clean`, `status`, `upgrade`, `worktree` | No scopes. |

## Scope shapes

- Labels and patterns: `//...`, `//pkg:target`. Only `dx run` accepts `@repo//...`.
- Files and directories: workspace-relative paths. A file resolves to the rules in its own package that use it. To find them, dx loads only that package and fetches only the repos its `BUILD` file loads from. Rules in other packages that use the file are not looked up; Bazel rebuilds them when you build them. A file that a `.bazelrc` flag names resolves to its owning targets only, and dx prints a `next:` line to run `dx check` to re-check everything that reads it. A directory becomes `//dir/...`. Paths with control characters are refused.
- `--here`: the current directory tree, as `//path/...` (`//...` at the root). Under `bazel run` it uses `BUILD_WORKING_DIRECTORY`. It does not combine with scopes. Accepted by `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, `license`, and `docs`.

Targets that do not fit the target platform are skipped by `build`, `test`, `coverage`, `lint`, `typecheck`, `format`, and `check`. Skipped tests report `skipped`. Pass `-- --noskip_incompatible_explicit_targets` to fail on them. `dx run` fails on them.

## Errors

All exit `2` unless noted.

- A failed `bazel query`: `query_failed`. A query that cannot start emits `query_launch_failed` and exits `1`.
- `--plan-only` without a scope.
