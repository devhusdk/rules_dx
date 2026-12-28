# Build

Use `dx build` to compile your code and find out what does not build.

```sh
dx build
```

This builds every target in the workspace. A _target_ is one thing Bazel can build or run, such as a library, a binary or a test. Name a target, a directory or a file to build less:

```sh
dx build //app:server
dx build src/server
```

More examples:

```sh
dx build --here
dx build --release //app:server
dx build --platform linux_arm64 //app:server
dx build --all-platforms //...
dx build --plan-only src/server/main.rs
dx build --timings //...
dx build --warm //app/...
dx build --report failures=failures.json //...
dx build //app:server -- --local_resources=cpu=4
```

To build a program and start it, use [`dx run`](run.md). To run tests, use [`dx test`](test.md).

## Usage

```text
dx build [--offline] [--here] [--plan-only] [--platform <name>|--all-platforms] [--debug|--release] [--timings] [--warm[=SECONDS]] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                       |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `--offline`                                                                            | Downloads nothing. Uses only what [`dx fetch`](fetch.md) fetched. Passes `--repository_disable_download` to Bazel. |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                  |
| `--plan-only`                                                                          | Prints the targets that would build, one per line, and builds nothing. Needs a scope.                              |
| `--platform <name>`                                                                    | Builds for this [platform](#platforms) instead of your machine.                                                    |
| `--all-platforms`                                                                      | Also builds each target for [every other platform it lists](#every-platform-a-target-lists).                       |
| `--debug`                                                                              | Compiles with the `dx_build_debug` [build mode](#build-modes).                                                     |
| `--release`                                                                            | Compiles with the `dx_build_release` [build mode](#build-modes).                                                   |
| `--timings`                                                                            | Prints [where the build time went](#timings).                                                                      |
| `--warm[=<seconds>]`                                                                   | [Fills the cache](#fill-the-cache) within a time limit and exits 0.                                                |
| `--report failures=<path>`                                                             | Writes the [failures](#failures-report) as JSON. Repeatable. `-` is stdout.                                        |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                             |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                            |

## Scopes

A scope is a Bazel target, a pattern, a file or a directory. A target has a label such as `//app:server`: the target `server` in the package `app`. A package is a directory with a `BUILD.bazel` file. A pattern such as `//app/...` means every target in `app` and below it. With no scope, dx builds `//...`, the whole workspace.

- A file builds the targets that use it.
- A target tagged `manual` that uses the file only through an aspect, such as a lint tool, is left out unless no other target uses the file. A tag is a word in a target's `tags` list.
- Targets that do not fit the platform are [skipped](#skipped-targets).

See [Scope defaults](scope-defaults.md).

## Output

Each build failure prints a line on stderr with the target and the message, then the compiler errors dx could read:

```text
dx: build failure: //app:server (<stage>/<category>, Rustc): <message>
```

The same failure from several targets prints once with a count.

The run ends with two lines on stderr. `--quiet` hides both.

```text
dx: 1234 processes: 500 disk cache hit, 300 remote cache hit, 400 linux-sandbox, 34 worker.
dx: 1234 actions, 434 executed, 800 cached (0 local, 500 disk, 300 remote)
```

- The first line is Bazel's own count of processes by kind. The kinds can add up to more than the total.
- In the second line, `executed` counts what Bazel ran, on your machine or remotely. `cached` counts what it took from a cache.

JSON emits `command_started`, the events below and `command_finished`:

- Each distinct failure is a `build_failure` event with its `diagnostics`. `count` and `targets` say which targets hit it.
- Skipped targets are in a `targets_skipped` notice. See [Skipped targets](#skipped-targets).
- `command_finished` has the counts in `actions`. Its `processes` field holds the process counts, such as `{"total": 1234, "by_kind": {"disk cache hit": 500, "linux-sandbox": 400}}`. It is absent when Bazel reports no processes.
- With `--plan-only`, the targets are in `targets` of `command_started`.

## Reports

`dx build` writes `failures`. See [Reports](README.md#reports) for how to name the file.

### Failures report

`--report failures=<path>` works on `dx build`, [`dx test`](test.md) and [`dx coverage`](coverage.md). dx also writes the file when nothing failed, with an empty list.

The file has `record_version`, `exit_code` (Bazel's), `complete`, `truncated`, `failures_omitted` and `failures`. When the build events are cut short or unreadable, `problem` has the reason and `complete` is `false`. The file holds at most 200 failures. `failures_omitted` counts the rest and `complete` is then `false`.

Each failure has:

- `target`, `configuration` and `target_kind`;
- `stage`, `category`, `tool` and `message`;
- `action`, with the `mnemonic` (Bazel's name for the kind of build step), the `primary_output` and the `exit_code`;
- `diagnostics`, the compiler errors dx could read;
- `stderr`, with `status`, `bytes`, `truncated`, `redacted_lines` and, when dx kept it, the `text`.

The `status` of `stderr` is one of:

| Status                           | Meaning                                                |
| -------------------------------- | ------------------------------------------------------ |
| `captured`                       | `text` has all of it.                                  |
| `truncated`                      | `text` has the start, up to 64 KiB.                    |
| `structured`                     | dx parsed it, so read `diagnostics` instead.           |
| `omitted_limit`                  | Earlier failures used up the 1 MiB for the whole file. |
| `remote`, `absent`, `unreadable` | dx could not read it.                                  |

dx drops the command lines Bazel prints. `redacted_lines` counts them.

## Exit codes

| Code         | Meaning                                                                                                              |
| ------------ | -------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success, also when Bazel skipped targets.                                                                            |
| `1`          | dx could not start the build, read its results or write a report.                                                    |
| `2`          | A usage or scope error, or a file that no target uses.                                                               |
| `36`         | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace. |
| Bazel's code | Bazel failed.                                                                                                        |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

## Fill the cache

Use `--warm` in a setup script, so a later session starts from a warm cache:

```sh
dx build --warm //app/...
```

The build stops after 270 seconds, or after the number you give, such as `--warm=120`. What it
finished stays cached. dx exits 0 even when the build stopped or failed, so your script goes on. A
usage error still fails, and so does <kbd>Ctrl</kbd>+<kbd>C</kbd>.

## Build modes

A build mode sets how code is compiled. `dx build`, `dx test`, `dx bench` and `dx run` use `dx_build_dev` unless you pass `--debug` or `--release`. The two flags conflict with each other, and with another dx build mode passed as `--config` after `--`. `dx coverage` sets no build mode.

`dx generate`, `format`, `lint`, `typecheck`, `check`, `docs` and `sync` also use `dx_build_dev` when a `.bazelrc` file defines it, unless you pass another dx build mode after `--`. Bazel can then reuse its work between `dx check` and `dx test`.

## Platforms

A platform is the operating system and processor a target is built for. `--platform` works on `dx build`, `dx test`, `dx coverage` and `dx run`. It takes a name, such as `linux_arm64` or `android_arm64`, or the label of your own `platform` target:

```sh
dx build --platform windows_x86_64 //app
dx build --platform //tools:board //firmware/...
```

- An unknown name exits `2` and lists the names dx knows.
- A target that sets [`platforms`](https://github.com/devhusdk/rules_dx/blob/main/platforms/README.md) keeps its own choice when the platform is not on its list.
- Tests and `dx run` start the program they built, so they need a machine that can run it.
- The run does not refresh `.cache/dx`, which is for your machine.

### Every platform a target lists

A target with several entries in its `platforms` list builds for one of them. `--all-platforms` builds the others too:

```sh
dx build --all-platforms //...
```

- dx builds the whole scope once, then once more for each other platform, with only the targets that list it. A target without `platforms` builds once.
- It stops at the first build that fails.
- Each extra platform can take about as long as a build of its own. Use it in CI, not for each edit.
- It does not combine with `--platform`, `--timings` or the Bazel option `--platforms`.

### Skipped targets

`dx build`, `dx test`, `dx coverage` and `dx bench` skip the targets in your scope that cannot build for the platform, and say how many:

```text
dx: skipped 3 targets incompatible with this platform; dx status --all lists what it lacks
```

A Python target whose `dep_group` does not have a package it needs is skipped too, on every platform. It has its own line, which names one such target and package:

```text
dx: skipped 2 targets whose dep_group lacks a package, such as pytest for //app:parse_test; dx generate --apply sets the dep_group
```

With `--all-platforms`, the line for each other platform names it.

In JSON each line is a `targets_skipped` notice. `skipped` has an entry per reason with the `labels` of the targets and the `reason`, such as `Haskell is not supported on windows_arm64. Reason: ...` or the constraint the platform lacks. `reason` is absent when Bazel does not name one.

To fail on these targets instead, pass `-- --noskip_incompatible_explicit_targets`.

## Timings

```sh
dx build --timings //...
```

`--timings` works on `dx build`, `dx test`, `dx coverage` and `dx run`. On `dx run` it covers the build step. It prints:

- the wall time;
- the critical path, the longest chain of steps that had to wait for each other, and its five slowest steps;
- the share of cache hits (disk, remote, local) and the bytes downloaded;
- the most memory Bazel's server used;
- CPU time by kind of step, except on `dx run`;
- the ten slowest steps, and the time spent fetching repositories.

The trace goes to `.cache/dx/timings/<run id>.json.gz`. dx keeps the last five. The report goes to `.cache/dx/timings/report.json`. JSON has it as the message of a `timings_report` notice.

### Trace every Bazel call

Set `DX_PROFILE_DIR` to keep a trace of each Bazel `build`, `test`, `coverage` and `run` call dx makes, including those inside `dx check`:

```sh
DX_PROFILE_DIR=/tmp/dx-traces dx check
```

dx creates the directory, and stops if it cannot. Each call writes two files, which dx never deletes:

- `<time>-<pid>-<n>-<verb>.json.gz`, the trace. Your own `--profile` option turns it off.
- `<time>-<pid>-<n>-<verb>.execlog.zst`, a compact log of every action with its cache result. Your own `--execution_log_compact_file`, `--execution_log_json_file` or `--execution_log_binary_file` turns it off, also from a `.bazelrc` line that applies to the call.

## Bazel options

Put Bazel options after `--`:

```sh
dx build //app -- --local_resources=cpu=4
```

[`dx run`](run.md) differs: there, everything after `--` goes to your program. Startup options go in `--bazel-startup-option`. After `--` they exit `2`.

### What dx hides from Bazel's output

When stdout is not a terminal, or a coding agent gets JSON, dx passes Bazel `--show_progress_rate_limit=60`, `--noshow_loading_progress`, `--noshow_timestamps`, `--curses=no` and `--test_summary=none`, and hides Bazel's `INFO:` and `DEBUG:` messages. You still see what your build steps print, such as compiler warnings, and `print("WARNING: ...")` messages from build files.

To see everything, pass `-v`. Your own `--ui_event_filters` after `--` also stops dx from hiding messages. On Windows, dx hides none of these messages when stderr is a terminal.

### Output over 1 MiB

Bazel prints at most 1 MiB of what one action writes to stdout, and the same for stderr. For more it prints none of it, only `exceeds maximum size of --experimental_ui_max_stdouterr_bytes` with the path of the full text. Read that file before the next build, which can delete it. To print any size, pass `-- --experimental_ui_max_stdouterr_bytes=-1`.

### Sandboxes in memory

On Linux outside CI, `dx build`, `dx test`, `dx coverage` and `dx run` pass `--sandbox_base=/dev/shm` when `/dev/shm` has at least 8 GiB free. This speeds up sandboxed build steps. In a [`dx worktree`](worktree.md) slot, it also needs room in the slot's share of memory.

dx leaves it out when you pass `--sandbox_base` or `--experimental_sandbox_base`, or when a line in any of your rc files sets one. If a run fails with `No space left on device` under `/dev/shm`, free space there or pass `-- --sandbox_base=`.

### Test options that slow down builds

A `test` line in your rc files can set an option that changes the test configuration, such as `--test_env`, `--test_arg` or `--runs_per_test`. Bazel then analyses your targets again each time you switch between `dx build` and `dx test`. dx prints a warning with the file, the line and the option.

Use `common` instead of `test` on that line, or set the value on the test target, for example with its `env` or `args` attribute.

### Protected flags

dx needs these Bazel flags for its own output. If you pass another value after `--`, dx exits `2` before Bazel starts:

- `--build_event_binary_file` and `--build_event_binary_file_path_conversion`.
- In a workspace with Rust: `clippy_output_diagnostics` and `rustc_output_diagnostics`, under `--@rules_dx//config:` and `--@rules_rust//rust/settings:`. dx sets them to `true`.
- For `coverage`: `--combined_report=lcov` and `--build_tests_only=false`.

For `test`, `coverage` and `bench`, dx sets `--remote_download_outputs=minimal`, so a remote cache sends only the test logs and coverage files. To also download the outputs of your targets, pass `-- --remote_download_toplevel`. For everything, pass `-- --remote_download_all`.

## Keeping `.cache/dx` in step

`dx sync` sets up your editor and tools in `.cache/dx`. In a workspace where you have run it, dx runs it again after a successful `dx build`, `dx test`, `dx coverage`, `dx run` or `dx check`. It uses the targets of your last `dx sync` and the Bazel options of the command it follows. After `build`, `test` and `run` it uses their build mode too.

When something changed, dx prints `dx: synced .cache/dx (codegen changed)` on stderr. A sync that fails prints `dx: warning: sync_failed: <reason>; next: dx sync` and does not change the exit code.

CI, `--quiet`, `--here` and `--platform` skip this sync.

## Stop a build

Ctrl-C, `SIGTERM` and `SIGHUP` stop the run. dx passes the signal to the processes it started and kills Bazel if it still runs after 10 seconds. dx then ends by the same signal, so your shell sees `128` plus the signal number.
