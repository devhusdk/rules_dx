# Build

Use `dx build` to compile your code and see what does not build.

```sh
dx build
dx build //app:server
dx build src/server
dx build --release //app:server
dx build --platform linux_arm64 //app:server
dx build --all-platforms //...
dx build --plan-only src/server/main.rs
dx build --report failures=failures.json //...
dx build //app:server -- --local_resources=cpu=4
```

To build a program and start it, use [`dx run`](run.md). To run tests, use [`dx test`](test.md).

## Usage

```text
dx build [--offline] [--here] [--plan-only] [--platform <name>|--all-platforms] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                 |
| -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `--offline`                                                                            | Downloads nothing. Uses only what [`dx fetch`](fetch.md) or an earlier run fetched.          |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                            |
| `--plan-only`                                                                          | Prints the targets that would build and builds nothing. Needs a scope.                       |
| `--platform <name>`                                                                    | Builds for another [platform](#platforms).                                                   |
| `--all-platforms`                                                                      | Also builds each target for [every other platform it lists](#every-platform-a-target-lists). |
| `--debug`, `--release`                                                                 | Picks the [build mode](#build-modes).                                                        |
| `--timings`                                                                            | Prints [where the build time went](#timings).                                                |
| `--report failures=<path>`                                                             | Writes the [failures](#failures-report) as JSON. Repeatable. `-` is stdout.                  |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                       |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                      |

## Scopes

A scope is a label, a pattern, a file or a directory. With no scope, dx builds `//...`. A file builds the targets that use it. A target tagged `manual` that uses the file only through a lint tool or similar is left out, unless no other target uses it. See [Scope defaults](scope-defaults.md).

## Output

Each failure prints the target and the message, then the compiler errors dx could read. The same failure from several targets prints once with a count.

```text
dx: build failure: //app:server (<stage>/<category>, Rustc): <message>
```

The run ends with two lines, which `--quiet` hides:

```text
dx: 1234 processes: 500 disk cache hit, 300 remote cache hit, 400 linux-sandbox, 34 worker.
dx: 1234 actions, 434 executed, 800 cached (0 local, 500 disk, 300 remote)
```

With `--output json` you get, between `command_started` and `command_finished`:

- a `build_failure` event per distinct failure, with `diagnostics`, `count` and `targets`;
- a `targets_skipped` notice for [skipped targets](#skipped-targets);
- in `command_finished`, the counts in `actions`, with Bazel's process counts in `processes` (absent when Bazel reports none).

With `--plan-only`, the targets are in `targets` of `command_started`.

## Reports

`dx build` writes `failures`. See [Reports](README.md#reports) for how to name the file.

### Failures report

`--report failures=<path>` works on `dx build`, [`dx test`](test.md) and [`dx coverage`](coverage.md). The file is written even when nothing failed.

It has `record_version`, `exit_code` (Bazel's), `complete`, `truncated`, `failures_omitted` and `failures`. It holds at most 200 failures. If some are left out, or the build events are cut short or unreadable, `complete` is `false`; in the second case `problem` says why.

Each failure has:

- `target`, `configuration` and `target_kind`;
- `stage`, `category`, `tool` and `message`;
- `action`, with `mnemonic`, `primary_output` and `exit_code`;
- `diagnostics`, the compiler errors dx could read;
- `stderr`, with `status`, `bytes`, `truncated`, `redacted_lines` (command lines dx dropped) and `text` when kept.

| `stderr.status`                  | Meaning                                                |
| -------------------------------- | ------------------------------------------------------ |
| `captured`                       | `text` has all of it.                                  |
| `truncated`                      | `text` has the first 64 KiB.                           |
| `structured`                     | dx parsed it, so read `diagnostics`.                   |
| `omitted_limit`                  | Earlier failures used up the 1 MiB for the whole file. |
| `remote`, `absent`, `unreadable` | dx could not read it.                                  |

## Exit codes

| Code         | Meaning                                                                                                              |
| ------------ | -------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success, also when Bazel skipped targets.                                                                            |
| `1`          | dx could not start the build, read its results or write a report.                                                    |
| `2`          | A usage or scope error, or a file that no target uses.                                                               |
| `36`         | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace. |
| Bazel's code | Bazel failed.                                                                                                        |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

## Build modes

`dx build`, `dx test`, `dx bench` and `dx run` use `dx_build_dev` unless you pass `--debug` or `--release`. You can't combine these with each other or with another dx build mode as `--config` after `--`. `dx coverage` sets no build mode.

`dx generate`, `format`, `lint`, `typecheck`, `check`, `docs` and `sync` also use `dx_build_dev` when a `.bazelrc` file defines it, so Bazel can reuse work between `dx check` and `dx test`.

## Platforms

`--platform` works on `dx build`, `dx test`, `dx coverage`, `dx bench` and `dx run`. It takes a name such as `linux_arm64` or `android_arm64`, or the label of your own `platform` target:

```sh
dx build --platform windows_x86_64 //app
dx build --platform //tools:board //firmware/...
```

- An unknown name exits `2` and lists the names dx knows.
- A target that sets [`platforms`](https://github.com/devhusdk/rules_dx/blob/main/platforms/README.md) keeps its own choice when the platform is not on its list.
- Tests and `dx run` start what they built, so your machine must be able to run it.
- The run does not refresh `.cache/dx`.

### Every platform a target lists

A target with several entries in `platforms` builds for one of them. `--all-platforms` builds the others too:

```sh
dx build --all-platforms //...
```

dx builds the whole scope, then once more per other platform with only the targets that list it, and stops at the first failure. Each pass can take as long as a full build, so use it in CI. It does not combine with `--platform`, `--timings` or `--platforms`.

### Skipped targets

`dx build`, `dx test`, `dx coverage` and `dx bench` skip targets that can't build for the platform, and say how many:

```text
dx: skipped 3 targets incompatible with this platform; dx status --all lists what it lacks
dx: skipped 2 targets whose dep_group lacks a package, such as pytest for //app:parse_test; dx generate --apply sets the dep_group
```

The second line is for Python targets whose `dep_group` is missing a package, on any platform. In JSON both are `targets_skipped` notices, whose `skipped` entries have the `labels` and, when Bazel names one, the `reason`.

To fail instead of skipping, pass `-- --noskip_incompatible_explicit_targets`.

## Timings

```sh
dx build --timings //...
```

`--timings` works on `dx build`, `dx test`, `dx coverage` and `dx run` (build step only). It shows the wall time, the critical path, cache hits, downloads, peak Bazel memory, CPU time by kind of step (not on `dx run`), the slowest steps and repository fetch time.

The last five traces stay in `.cache/dx/timings/<run id>.json.gz`, the report in `.cache/dx/timings/report.json`. JSON sends it as a `timings_report` notice.

### Trace every Bazel call

Set `DX_PROFILE_DIR` to keep a trace of every Bazel `build`, `test`, `coverage` and `run` call dx makes, including those inside `dx check`:

```sh
DX_PROFILE_DIR=/tmp/dx-traces dx check
```

Each call writes `<time>-<pid>-<n>-<verb>.json.gz` (the trace) and `.execlog.zst` (every action and its cache result). dx never deletes them. Your own `--profile` or execution log option turns the matching file off.

## Bazel options

Put Bazel options after `--`. On [`dx run`](run.md), everything after `--` goes to your program instead. Startup options go in `--bazel-startup-option`; after `--` they exit `2`.

### What dx hides from Bazel's output

When stdout is not a terminal, or a coding agent gets JSON, dx turns down Bazel's progress and hides its `INFO:` and `DEBUG:` messages. Compiler warnings and `print("WARNING: ...")` from build files still show. Pass `-v` to see everything. On Windows, nothing is hidden when stderr is a terminal.

### Output over 1 MiB

If one action prints more than 1 MiB, Bazel prints only `exceeds maximum size of --experimental_ui_max_stdouterr_bytes` and the path of the full text. Read it before the next build, or pass `-- --experimental_ui_max_stdouterr_bytes=-1`.

### Sandboxes in memory

On Linux outside CI, `dx build`, `dx test`, `dx coverage` and `dx run` put sandboxes in `/dev/shm` when it has at least 8 GiB free. If a run fails there with `No space left on device`, free space or pass `-- --sandbox_base=`. Setting your own `--sandbox_base` turns this off.

### Test options that slow down builds

A `test` line in an rc file that sets an option such as `--test_env`, `--test_arg` or `--runs_per_test` makes Bazel reanalyze each time you switch between `dx build` and `dx test`. dx warns with the file and line. Use `common` instead of `test`, or set `env` or `args` on the test target.

### Protected flags

dx needs these flags, so another value after `--` exits `2`:

- `--build_event_binary_file` and `--build_event_binary_file_path_conversion`.
- In a Rust workspace, `clippy_output_diagnostics` and `rustc_output_diagnostics` under `--@rules_dx//config:` and `--@rules_rust//rust/settings:`.
- For `coverage`, `--build_tests_only=false`.

`dx test`, `coverage` and `bench` download only test logs and coverage files from a remote cache. To get build outputs too, pass `-- --remote_download_toplevel` or `--remote_download_all`.

## Keeping `.cache/dx` in step

In a workspace where you have run [`dx sync`](sync.md), dx runs it again after a successful `build`, `test`, `coverage`, `run` or `check`, with the targets of your last sync. It prints `dx: synced .cache/dx (codegen changed)` when something changed. A failed sync only warns (`sync_failed`). CI, `--quiet`, `--here` and `--platform` skip it.

## Stop a build

Ctrl-C, `SIGTERM` and `SIGHUP` stop the run and the processes dx started, killing Bazel after 10 seconds if needed. Your shell sees `128` plus the signal number.
