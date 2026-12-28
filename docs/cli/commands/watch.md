# `dx watch`

Use `dx watch` to rerun a command each time you save a file.

```sh
dx watch build //app/...
dx watch test //cli/...
dx watch lint --output json //cli/...
dx watch run //app:bin
```

## Usage

```text
dx watch [--apply] [--debug|--release] [flags] <build|test|run|lint|typecheck|format|check> [scope ...] [-- bazel-options|app-args ...]
```

Flags and everything after `--` go to the watched command, which checks them as usual.

## Flags

| Flag                                                                                   | What it does                                                                       |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `--apply`                                                                              | Writes on every run. Without it, `lint`, `typecheck`, `format` and `check` report. |
| `--debug`, `--release`                                                                 | Picks the build mode.                                                              |
| `--here`                                                                               | Resolves the scope from the current directory, once.                               |
| `--poll`                                                                               | Polls every second instead of using the file watcher.                              |
| `--fail-on`, `--report`, `--diff`, `--unsafe`, `--include-edits`, `--max-findings`     | Passed on to the command when it takes them.                                       |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                             |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                            |

## Scopes

The watched command's scopes, resolved again on each run. Other commands fail with `not watchable`. `dx watch` refuses to start when `CI=true`.

## Behavior

- Changes under `.cache/dx/`, `.git/`, `bazel-*`, dx's files in `.dx/` and your `--report` files are ignored. `BUILD` and `MODULE.bazel` edits trigger a run.
- A change during a run queues one more. A failing command doesn't stop the watch.
- `watch run` restarts the app on each change: `SIGTERM`, then a kill after 10 seconds. The app gets no stdin.
- If nothing triggers but `git status` shows a change, try `--poll`: containers and network mounts often miss file events.

## Output

Each run shows the command's output, a header and a pass/fail line:

```text
watch:test:debounce=200ms scope=//... iteration=1
iteration 1: ok in 4.2s; watching (Ctrl-C to stop)
changed /work/repo/src/main.rs (+1 more)
```

`--quiet` drops the extra lines. With `--output json`, `--diff` or `--report <format>=-` they go to stderr. In JSON each run is one event stream. `dx watch` writes no reports of its own.

## Exit codes

Watch runs until you stop it.

| Code  | Meaning                                                             |
| ----- | ------------------------------------------------------------------- |
| `2`   | Usage error, `not watchable`, or `CI=true`.                         |
| `36`  | The watcher could not start or lost the workspace (`watch_failed`). |
| `129` | `SIGHUP`.                                                           |
| `130` | Ctrl-C.                                                             |
| `141` | stdout closed.                                                      |
| `143` | `SIGTERM`.                                                          |
