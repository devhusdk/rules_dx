# Build, test, and coverage

Use `dx build`, `dx test`, `dx coverage` and `dx run` to build your code, run its tests, measure test coverage, and start a program.

```sh
dx build //...
dx test //pkg/...
dx test //pkg/... -- --test_filter=case_name
dx coverage --report lcov=lcov.info //pkg/...
dx run //app:bin -- --port=8080
```

A few Bazel words this page uses:

- A *target* is one thing Bazel can build or run, such as a library, a binary or a test.
- A *package* is a directory with a `BUILD.bazel` file. It holds targets.
- A *label* names one target. `//pkg:name` is the target `name` in the package `pkg`.
- A *pattern* names many targets. `//pkg/...` is every target in `pkg` and below it. `//...` is every target in the workspace.

## `dx build`

Build targets.

```text
dx build [--offline] [--here] [--plan-only] [--platform <name>|--all-platforms] [--debug|--release] [--timings] [--report failures=<path>] [scope...] [-- bazel-options...]
```

```sh
dx build //...
dx build --release //app -- --local_resources=cpu=4
dx build --platform linux_arm64 //app
dx build --all-platforms //...
```

## `dx test`

Build and run tests.

```text
dx test [--offline] [--here] [--plan-only] [--platform <name>] [--debug|--release] [--timings] [--report junit|failures|results=<path>] [scope...] [-- bazel-options...]
```

```sh
dx test //pkg/...
dx test //pkg:test -- --test_filter=case_name
```

## `dx coverage`

Run tests and collect LCOV coverage. With a `dx.toml [coverage]` table, also fail below its minimums, see [Coverage minimums](#coverage-minimums).

```text
dx coverage [--here] [--plan-only] [--platform <name>] [--timings] [--fail-on info|warning|error] [--report lcov|sources|failures|results=<path>] [scope...] [-- bazel-options...]
```

```sh
dx coverage //pkg/...
dx coverage --report lcov=lcov.info
```

## `dx run`

Build runnable targets, then run them one after another.

```text
dx run [--platform <name>] [--debug|--release] [--timings] [--bazel-option <token>]... [scope...] [-- app-args...]
```

```sh
dx run //app
dx run --release //app -- --port 8080
```

- Args after `--` go to the app, not to Bazel.
- `--bazel-option <token>` passes one Bazel option to the build and the run. Repeat it for more.
- With no scope, dx runs the only executable target under `//...`. If there are several, it fails with `pass one of: ...` and lists up to 10.
- Labels and patterns run in the order you give. A file or directory scope must match exactly one runnable target.
- With several targets, dx first runs a `cquery` to find the ones incompatible with this platform. It skips each of them and prints `dx: skipped <label>: incompatible with this platform` (a `targets_skipped` notice in JSON). If every target is incompatible, `dx run` fails with `invalid_scope`. A single target is left to Bazel.
- The first app that exits nonzero stops the rest, and `dx run` exits with that app's code. JSON adds an `application_failed` error with the code in `status`.
- `dx run` never publishes. Use `dx deploy` for that. An apply flag is a usage error. `dx run` works with `CI=true`.
- Text output prints `dx: <label> exited <code>` for each app. `dx run` writes no reports.

## Flags

| Flag | Commands | What it does |
| --- | --- | --- |
| `--offline` | `build`, `test` | Never download. Use only what [`dx fetch`](fetch.md) fetched. Passes `--repository_disable_download` to Bazel and to the scope queries. |
| `--here` | `build`, `test`, `coverage` | Use the current directory tree: `//path/...`, or `//...` at the workspace root. |
| `--plan-only` | `build`, `test`, `coverage` | Print the targets that would run and exit `0` without building or running tests. Works with file and label scopes, so `dx test src/lib.rs --plan-only` shows what that file runs. Without a scope, exits `2`. |
| `--platform <name>` | all four | Build for this platform instead of the host. See [Platforms](#platforms). |
| `--all-platforms` | `build` | Also build each target for every other platform in its `platforms` list. See [Platforms](#platforms). |
| `--debug` | `build`, `test`, `run` | Compile with the `dx_build_debug` build mode. |
| `--release` | `build`, `test`, `run` | Compile with the `dx_build_release` build mode. |
| `--timings` | all four | Print where build time went. For `run`, it reports on the build step. |
| `--fail-on info\|warning\|error` | `coverage` | Fail on findings of this severity or worse. Default `warning`. |
| `--bazel-option <token>` | `run` | Pass one Bazel option to the build and the run. Repeatable. |
| `--report <kind>=<path>` | `build`, `test`, `coverage` | Write a report. Repeatable. `-` is stdout. |
| `-o, --output text\|json` | all four | Choose the output format. |
| `--workspace <dir>` | all four | Use this workspace directory. |
| `-q, --quiet` | all four | Hide summaries. |
| `-v, --verbose` | all four | Show more logs, including full Bazel output. |
| `--color auto\|always\|never` | all four | Set color output. |
| `--bazel-startup-option <token>` | all four | Pass one Bazel startup option. Repeatable. |

With neither `--debug` nor `--release`, dx uses the `dx_build_dev` build mode. `--debug` and `--release` conflict. Both change compilation only.

`dx generate`, `format`, `lint`, `typecheck`, `check`, `docs` and `sync` also build with `dx_build_dev` when a `.bazelrc` file defines it, unless you pass another dx build mode after `--`. Bazel then keeps its analysis from `dx check` to `dx test`. `dx coverage` sets no build mode.

`--timings` passes `--profile` to Bazel and prints:

- wall time;
- the critical path and its top five actions, with Bazel mnemonics when the trace has them;
- the cache hit rate (disk, remote, local) and bytes downloaded;
- Bazel peak heap;
- CPU time per action mnemonic, from the build event stream (absent for `run`);
- the ten slowest actions and the repository fetch time.

The trace goes to `.cache/dx/timings/<run id>.json.gz`. dx keeps the last five. The report goes to `.cache/dx/timings/report.json`. With `--output=json`, the report is the message of a `timings_report` notice.

To keep a trace of every Bazel `build`, `test`, `coverage` and `run` call dx makes, including the ones inside `dx check`, set `DX_PROFILE_DIR=<dir>`. dx creates the directory if it is missing and stops if it cannot. Each call writes a trace to `<dir>/<time>-<pid>-<n>-<verb>.json.gz` and a compact execution log, which lists every action with its cache result, to `<dir>/<time>-<pid>-<n>-<verb>.execlog.zst`. dx keeps them all and prints no report. A `--profile` in your Bazel options turns off the dx trace. A `--execution_log_compact_file`, `--execution_log_json_file` or `--execution_log_binary_file` in your Bazel options or in a `.bazelrc` line that applies to the call turns off the dx execution log.

## Scopes

A scope picks what to run. Pass labels, patterns, files, or directories. With no scope, dx uses `//...`.

- A file runs the targets that own it. A target tagged `manual` that uses the file only through an aspect, such as a lint tool, is left out unless no other target uses the file.
- For `test` and `coverage`, a file runs the tests in its package. Tests in other packages do not run, even when they depend on its owning targets. Name them or their package to run them.
- A test tagged `manual` runs only when it owns the file. A *tag* is a word in a target's `tags` list.
- `test` passes `--build_tests_only`, so Bazel builds only the tests in scope and what they depend on. Pass `-- --nobuild_tests_only` to also build the other targets in scope.
- For `coverage`, a pattern leaves out `testonly` targets that are not tests. They still build when a test depends on them.
- `--here` uses the current directory tree.
- `--here` does not combine with scopes.

`dx test //...` in a workspace with no test targets prints `the workspace has no test targets` and exits `0`. A narrower pattern with no tests exits `1` with `no_tests`.

For more on scopes, read [Scope defaults](scope-defaults.md).

## Platforms

`--platform` takes a platform name, such as `linux_arm64` or `android_arm64`, or the label of your own `platform` target:

```sh
dx build --platform windows_x86_64 //app
dx build --platform //tools:board //firmware/...
```

- An unknown name exits `2` and lists the names dx knows.
- A target that sets [`platforms`](https://github.com/devhusdk/rules_dx/blob/main/platforms/README.md) keeps its own choice when the platform is not on its list.
- dx skips the targets that cannot build for the platform and prints how many.
- Tests and `dx run` start the program they built, so they need a machine that can run it.
- The run does not refresh `.cache/dx`, which is for the host.

A target with several entries in its `platforms` list builds for one of them. `--all-platforms` builds the others too:

```sh
dx build --all-platforms //...
```

- dx runs one Bazel build for the whole scope, then one more for each other platform, with only the targets that list it. A target without `platforms` builds once.
- It stops at the first platform that fails. It prints the skipped targets for each platform.
- Each extra platform takes about as long as a build of its own. Use it in CI, not for each edit.
- It does not combine with `--platform`, `--timings` or the Bazel option `--platforms`.

## Bazel options

Args after `--` go to Bazel, except on `dx run`. Bazel startup options after `--` exit `2`. Use `--bazel-startup-option` for those.

```sh
dx build //app -- --local_resources=cpu=4
```

When stdout is not a terminal, dx passes Bazel these quiet flags: `--show_progress_rate_limit=60`, `--noshow_loading_progress`, `--noshow_timestamps`, `--curses=no` and `--test_summary=none`. dx then hides Bazel's `INFO:` and `DEBUG:` messages itself. It still shows everything your actions write, such as compiler warnings, and `print("WARNING: ...")` messages, such as module extension warnings. `-v` keeps full Bazel output, and so does your own `--ui_event_filters` after `--`.

On Windows, when stderr is a terminal, dx hides none of these messages.

Bazel prints at most 1 MiB of an action's stdout, and the same of its stderr. When an action writes more, Bazel prints none of it and says `exceeds maximum size of --experimental_ui_max_stdouterr_bytes`, with the path of the file that holds the full text. Read that file before the next build, which deletes it. To print output of any size, pass `-- --experimental_ui_max_stdouterr_bytes=-1`.

`build`, `test` and `coverage` also pass `--skip_incompatible_explicit_targets`, so targets that cannot build on this platform are skipped.

When Bazel skips targets this way, dx prints `dx: skipped N targets incompatible with this platform; dx status lists what it lacks`. With `--output=json` the `targets_skipped` notice also has a `labels` field: the sorted, unique labels of the skipped targets. Its `targets` field has one entry per skipped target and configuration, with the `label`, the `configuration` ID and the `reason`, such as `Haskell is not supported on windows_arm64. Reason: ...` or the constraint of yours that the platform lacks. An entry has no `reason` if Bazel does not name the constraint. With `--all-platforms` the message names the platform instead of `this platform`.

On Linux outside CI, `build`, `test`, `coverage` and `run` also pass `--sandbox_base=/dev/shm` when `/dev/shm` has at least 8 GiB free, which speeds up sandboxed actions. In a `dx worktree` slot it also needs room in the slot's memory share; see [`dx worktree`](worktree.md). dx leaves it out when any rc file sets `--sandbox_base` or `--experimental_sandbox_base` (in any section, `--config` ones included) or when you pass either after `--`. If a run fails with `No space left on device` under `/dev/shm`, free it or pass `-- --sandbox_base=`.

When a `test` line in your rc files sets an option that changes the test configuration, such as `--test_env`, `--test_arg` or `--runs_per_test`, dx commands that run Bazel print one warning naming the file, the line and the option, without its value. Bazel then analyses the targets again each time you switch between `dx build` and `dx test`. Use `common` instead of `test` on that line, or set the value on the test target, for example with its `env` or `args` attribute.

## Protected flags

dx sets these Bazel flags. If you pass another value after `--`, dx exits `2` before Bazel starts.

- In a workspace with Rust, `--@rules_dx//config:clippy_output_diagnostics=true` and `--@rules_dx//config:rustc_output_diagnostics=true`, plus the same settings under `@rules_rust//rust/settings`.
- `--build_event_binary_file` and `--build_event_binary_file_path_conversion`.
- `--remote_download_outputs=minimal` and `--remote_download_regex=.*/testlogs/.*|.*\.dx_coverage_sources\.txt` for `test`, `coverage` and `bench`, so only test logs and coverage files are downloaded. Pass `--remote_download_toplevel` to also download the outputs of the targets, or `--remote_download_all` to download everything.
- `--combined_report=lcov` for `coverage`.
- `--build_tests_only` for `coverage`. Only `--build_tests_only=false` is accepted.

## Output

Text output ends with two lines on stderr. The first is the process summary, such as `dx: 1234 processes: 500 disk cache hit, 300 remote cache hit, 400 linux-sandbox, 34 worker.`. It lists the kinds in Bazel's order: disk cache hit, remote cache hit, internal, then the rest alphabetically. The total is the one Bazel reports. The kind counts can add up to more. The second is `dx: <total> actions, <executed> executed, <cached> cached (<local> local, <disk> disk, <remote> remote)`. `<remote>` counts remote cache hits. `<executed>` counts processes Bazel ran, locally or remotely. `--quiet` hides both.

JSON carries the process counts as `actions.processes` in `command_finished`: `{"total": 1234, "by_kind": {"disk cache hit": 500, "linux-sandbox": 400}}`. It is absent when Bazel reports no processes.

Each Bazel failure prints a `dx: build failure:` line with its compiler diagnostics. dx reads rustc, clippy, and the gcc-style output of cc, javac, go, kotlinc, scalac, tsc, csc and swiftc. JSON adds a `build_failure` event per failure.

`dx test` prints one line per failed result, then the last 40 lines of its `test.log`, at most 8 KiB, indented by two spaces:

```text
dx: failed: //pkg:test: case_a, case_b and 2 more (log: <path>/test.log)
  case_b: expected 3, got 4
  FAILED: 2 of 5 cases
```

`dx test` and `dx coverage` print each failed result as soon as its test finishes. Every 60 seconds they print a count on stderr:

```text
dx: test: 12/40 tests finished, 1 failed, 3m00s
```

JSON adds a `test_outcome` event per result that did not plainly pass. A failed result carries `log_path` and `log_tail`, the same tail of `test.log`. Each case in it has `classname`, `name`, `outcome` and `message`. It also has `file` and `line` when the report's `file` and `line` attributes, or the first workspace-relative `path:line` in the failure text, give them. `results.json` cases carry the same fields.

`dx coverage` prints the total, such as `dx: coverage 83.4% (1204/1444 lines)`. With a `[coverage] min`, the minimum check prints the total instead. Then it lists up to ten least covered files as `percent covered/eligible path`. JSON carries the totals in the `coverage` event.

A production source that no test reported is a `coverage_sources_incomplete` gap when it sits in a package of the requested scope. With a scope such as `//pkg/...`, an unreported source of a dependency in another package is not a gap. `dx coverage //...` and `dx coverage` without a scope check every source. An unreported Rust or Go source without functions has nothing to measure and is not a gap. For Rust, code under a `cfg` that is false on the measured platform does not count.

A Rust module file is not a gap when every `mod` line that names it has a `cfg` that is false on the measured platform. A run on that other platform measures it.

`--output json` streams events while the command runs. An agent session defaults to `--output=json`. `--output` and `DX_OUTPUT` win.

## Reports

Pass `--report <kind>=<path>`. Repeat it for more reports. `-` writes to stdout.

| Report | Commands | Content |
| --- | --- | --- |
| `junit` | `test` | JUnit XML. |
| `results` | `check`, `test`, `coverage` | JSON with every test result. |
| `failures` | `build`, `test`, `coverage` | JSON with this run's failures. Written on success with an empty list. |
| `lcov` | `coverage`, `check --coverage` | Combined LCOV. |
| `sources` | `coverage`, `check --coverage` | JSON with the owned, absent, and orphan sources. |

- Relative paths start at the workspace root.
- Parent directories must exist.
- Two reports with the same path fail before anything runs.
- With `--output=json` and no `results` report, `dx test` writes `.cache/dx/results.json`.

The `results` file has `record_version`, `exit_code`, `run_id`, `complete`, and `results`. `run_id` matches `command_finished.run_id`. Each result has `target`, `outcome`, `shard`, `duration_millis`, and, when Bazel reports them, `size` (`small`, `medium`, `large` or `enormous`) and `timeout_seconds`. A cached result keeps the time of the run that produced it.

The `failures` file has `record_version`, `exit_code`, `complete`, `truncated`, `failures_omitted`, and `failures`. When the build events are cut short or unreadable, it adds `problem` with the reason and sets `complete` to `false`. It lists at most 200 failures. `failures_omitted` counts the rest, and any omitted failure sets `complete` to `false`.

Each failure has `target`, `configuration`, `stage`, `category`, `action`, `diagnostics`, and a `stderr` object. The `stderr` object has `status`, `bytes`, `truncated`, `redacted_lines`, and `text` when dx kept the text. `status` is one of:

- `captured`: the text is in `text`.
- `truncated`: `text` holds the start of the output, up to 64 KiB.
- `structured`: dx parsed the diagnostics, so `diagnostics` holds them instead.
- `omitted_limit`: earlier failures used up the 1 MiB budget for the whole file.
- `remote`, `absent`, or `unreadable`: dx could not read the text.

dx drops command lines and never reports environment variables.

## Keeping `.cache/dx` in step

After `dx build`, `dx test`, `dx coverage`, `dx run` or `dx check` succeeds in a workspace that `dx sync` has set up, dx runs `dx sync` again with the targets the last `dx sync` was given. The sync uses the build mode and the Bazel options of the command it follows. Bazel's action cache decides what to rebuild, so a sync with nothing changed is quick and writes nothing. When the selected setup changes, dx prints `dx: synced .cache/dx (codegen changed)` on stderr.

A failed sync prints `dx: warning: sync_failed: <reason>; next: dx sync` and keeps the exit code.

CI, `--quiet`, `--here` and `--platform` skip this sync.

## Test details

- Args after `--` reach the test binary through Bazel. `--test_arg` works on `test` and `coverage` only.
- `--test_filter` stays a Bazel option. For `rust_test` targets that use libtest, and `native_test` targets wrapping one, dx also passes it to the test binary.
- Tests run once. Only tests marked flaky retry, up to three attempts. A pass after a retry reports `passed_after_retry`.
- To retry one test: `dx test <label> -- --flaky_test_attempts=3`.
- A test Bazel skipped has outcome `skipped`.
- A test a tag or size filter removed has outcome `filtered`, and dx prints `tests_filtered`.
- Incomplete results fail the run even when Bazel passes, for example a missing `test.xml` or build events that end early.

## Coverage details

### Coverage minimums

Set the minimums once in `dx.toml`. `dx coverage` and the coverage phase of `dx check --coverage` both read them, so the two runs apply the same gate:

```toml
[coverage]
min = 80
min_changed_lines = 90
```

No flag sets a minimum. See [`[coverage]`](config.md#dxtoml-coverage) for the keys.

`min` counts the eligible lines of every production source in the scope. That includes the production sources the targets depend on, such as a shared library outside your patterns. It also fails on:

- a source missing from the LCOV;
- an LCOV path no target owns;
- an invalid exclusion marker.

A passing gate prints `coverage <percent>% (<covered>/<eligible> lines) meets minimum <n>% in cell <cell>`. A failing gate exits `1` with `coverage_below_minimum`.

`min_changed_lines` checks the lines added since the merge base of `HEAD` with `dx.toml [git] base`, else `origin/HEAD`, `main`, or `master`. The base and the merge base must be in the Git history; a shallow clone or a missing base fails with `changed_line_coverage_unavailable`. It exits `1` below the minimum, for a changed source the LCOV never saw, or on a Git failure.

A whole-workspace run (`//...`) also fails on a tracked source that no Bazel target owns. Add the file to a rule or delete it.

The correctness preset sets `coverage --instrument_test_targets`, so sources a test compiles itself are counted. Test-only sources count as support, not as eligible lines.

A test tagged `dx-no-coverage-collector` is a warning finding. At the default `--fail-on=warning`, `dx coverage` fails with `no_coverage_collector`. With `--fail-on=error`, it skips the test and prints one summary line per language. To skip a test on purpose, tag it `no-coverage`, or add this line to `.bazelrc`:

```text
coverage --test_tag_filters=-no-coverage,-dx-no-coverage-collector
```

When every test passes and every coverage report is empty, for example a scope of shell tests only, `dx coverage` succeeds with an empty LCOV and prints `coverage_empty`.

Zig tests run under kcov on Linux and write sancov counters on macOS and Windows. Fortran tests run under kcov, which runs on Linux only. A Fortran test on macOS or Windows, and a Zig or Fortran test on a Linux cell with no kcov pin in the rules_dx release write no coverage. The LCOV counts the sources of the libraries in `deps`, plus the test sources.

## Exclude code from coverage

Mark one line with `LCOV_EXCL_LINE`. Mark a block with `LCOV_EXCL_START` and `LCOV_EXCL_STOP`.

Each marker needs both:

- `reason: <text>`, up to 120 characters, on the marker line or the line before;
- `issue: <text>`, where the text contains a digit.

```text
let value = parse(input)?; // LCOV_EXCL_LINE - reason: parse never fails on fixed input, issue: 42
```

Write the marker in a comment of the file's language:

| Comment | Languages |
| --- | --- |
| `//` | Rust, Go, JS/TS, JVM languages, .NET, D, PHP, Zig, C and C++ |
| `#` | Python, Ruby, Perl, PowerShell, Julia, Elixir |
| `%` | Erlang |
| `--` | Haskell, Lua |
| `(* *)` | OCaml |

A marker that covers no instrumented line fails the `min` gate. A marker that excludes every instrumented line of a file fails it too.

## Signals

Ctrl-C, `SIGTERM`, and `SIGHUP` stop the run. Child processes get the signal. `dx test` and `dx coverage` first print the count line with `(interrupted)` and `dx: <test|coverage>: not finished: <labels>`. Any still running after 10 seconds are killed. dx then dies by the same signal, so the shell sees `128` plus the signal number.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Operational failure, `no_tests`, incomplete test results, incomplete coverage, coverage below minimum, a failed report write, or an app that failed to launch. |
| `2` | Usage, scope, or owner error, or a `dx run` scope with no runnable target, or a file or directory with several. |
| `3` | dx could not read a path in the scope, or could not create a temporary directory or the directory for the `--timings` trace. |
| Bazel's code | Bazel failed. dx keeps Bazel's exit code. `3` means tests failed. |
| The app's code | `dx run`: the first app that exited nonzero. |
| `128`+N | The app or dx died by signal N. |
