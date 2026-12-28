# Test

Use `dx test` to run your tests and see which ones fail and why.

```sh
dx test
```

This builds and runs every test in the workspace. Name a target, a directory or a file to run fewer:

```sh
dx test //pkg/...
dx test src/lib.rs
```

More examples:

```sh
dx test --here
dx test //pkg:parser_test -- --test_filter=case_name
dx test --plan-only src/lib.rs
dx test --release //pkg/...
dx test --report junit=junit.xml //...
dx test //pkg:parser_test -- --runs_per_test=20
```

To measure which lines your tests run, use [`dx coverage`](coverage.md).

## Usage

```text
dx test [--offline] [--here] [--plan-only] [--platform <name>] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                       |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `--offline`                                                                            | Downloads nothing. Uses only what [`dx fetch`](fetch.md) fetched. Passes `--repository_disable_download` to Bazel. |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                  |
| `--plan-only`                                                                          | Prints the targets that would run, one per line, and runs nothing. Needs a scope.                                  |
| `--platform <name>`                                                                    | Builds the tests for this [platform](build.md#platforms) instead of your machine.                                  |
| `--debug`                                                                              | Compiles with the `dx_build_debug` [build mode](build.md#build-modes).                                             |
| `--release`                                                                            | Compiles with the `dx_build_release` [build mode](build.md#build-modes).                                           |
| `--timings`                                                                            | Prints [where the time went](build.md#timings).                                                                    |
| `--report junit\|results\|failures=<path>`                                             | Writes a [report](#reports). Repeatable. `-` is stdout.                                                            |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                             |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                            |

Put Bazel options after `--`. See [Bazel options](build.md#bazel-options).

## Scopes

A scope is a Bazel target, a pattern, a file or a directory. A target has a label such as `//pkg:parser_test`: the target `parser_test` in the package `pkg`. A package is a directory with a `BUILD.bazel` file. A pattern such as `//pkg/...` means every target in `pkg` and below it. With no scope, dx tests `//...`, the whole workspace.

- A file runs the tests in its package. It does not look for tests in other packages that depend on the file. To run those, name them or their package. `--plan-only` shows what a file runs.
- A test tagged `manual` runs for a file when the test itself uses the file. A tag is a word in a target's `tags` list.
- dx passes `--build_tests_only`, so Bazel builds only the tests and what they need. To also build the other targets in the scope, pass `-- --nobuild_tests_only`.
- Tests that do not fit the platform are [skipped](build.md#skipped-targets).

`dx test` in a workspace without tests prints `the workspace has no test targets` and exits `0`. The reports you asked for are still written. A narrower scope without tests fails with `no_tests`. So does `dx test` when a test filter, such as `--test_tag_filters`, removes every test. Both exit `4`.

See [Scope defaults](scope-defaults.md).

## Output

dx prints each failed test as soon as it finishes: the names of up to three failed cases, the path of the log, and the last 40 lines of the log, at most 8 KiB:

```text
dx: failed: //pkg:parser_test: case_a, case_b, case_c and 1 more (log: <path>/test.log)
  case_d: expected 3, got 4
  FAILED: 4 of 5 cases
```

A test that passed only after a retry prints `dx: flaky success (passed after retry): <label>`. Every 60 seconds dx prints the progress on stderr:

```text
dx: test: 12/40 tests finished, 1 failed, 3m00s
```

Build failures and the two summary lines at the end look the same as in [`dx build`](build.md#output).

JSON emits the events of `dx build` and a `test_outcome` event for each result that did not plainly pass:

- `status` says what happened, such as `failed`, `timeout` or `passed_after_retry`.
- `log_path` and `log_tail` have the log and its last lines.
- `outputs_path` is the zip of the files the test wrote to its outputs directory, when there is one.
- `failing_cases` has up to 10 failed cases, and `failing_cases_omitted` counts the rest. Each case has `name`, `status` and, when known, `classname`, `message`, `path` and `line`. `path` and `line` come from the test report or the failure text.

The numbers of passed, failed and skipped tests are in `command_finished`.

## Reports

| Report     | Content                                                                          |
| ---------- | -------------------------------------------------------------------------------- |
| `junit`    | JUnit XML, which most CI systems read.                                           |
| `results`  | JSON with every test result.                                                     |
| `failures` | JSON with what failed to build. See [Failures report](build.md#failures-report). |

With `--output json` and no `results` report, dx writes the results to `.cache/dx/results.json`. See [Reports](README.md#reports) for how to name a file.

### Results report

The file has `record_version`, `run_id`, `exit_code` (Bazel's), `complete` and `results`. `run_id` is the same as in `command_finished`.

Each result has the `target`, `status` and `shard`, and the `duration_ms`, `log_path` and `cases` when dx knows them. A case has the same fields as in `failing_cases`, and passed cases are listed too. When Bazel reports them, it also has the `size` of the test (`small`, `medium`, `large` or `enormous`) and `timeout_seconds`. A cached result keeps the time of the run that produced it.

## Exit codes

| Code         | Meaning                                                                                                              |
| ------------ | -------------------------------------------------------------------------------------------------------------------- |
| `0`          | All tests passed, or the workspace has no tests.                                                                     |
| `1`          | Incomplete test results, or dx could not start the run or write a report.                                            |
| `2`          | A usage or scope error, or a file that no target uses.                                                               |
| `3`          | Tests failed.                                                                                                        |
| `4`          | A file, label or pattern without tests, or a test filter removed every test.                                         |
| `36`         | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace. |
| Bazel's code | Bazel failed in another way, for example because a target does not build.                                            |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

Results are incomplete when Bazel passes but something is missing, such as a `test.xml` file or the end of the build events.

## Run some cases of a test

```sh
dx test //pkg:parser_test -- --test_filter=case_name
```

`--test_filter` is a Bazel option, and each test framework decides how to read it. Rust's own test harness does not read it. When every test in the scope is a `rust_test` with that harness, or a `native_test` that wraps one, dx also passes the filter to the test program. So name the Rust test instead of a wide pattern.

To pass other arguments to the test program, use `-- --test_arg=<arg>`. Commands that run no tests, such as `dx build`, reject `--test_arg` with exit code `2`.

## Flaky tests

A test runs once. A test marked `flaky = True` gets up to three attempts. To retry another test:

```sh
dx test //pkg:parser_test -- --flaky_test_attempts=3
```

A pass after a retry has the outcome `passed_after_retry` and does not fail the run.

## Tests that did not run

- A test that does not fit the platform is listed in the `targets_skipped` notice, and has the outcome `skipped` in the `results` report.
- A test that a tag or size filter removed has the outcome `filtered`. dx prints a `tests_filtered` notice.

## Stop a test run

Ctrl-C, `SIGTERM` and `SIGHUP` stop the run. dx first prints the progress line with `(interrupted)`, then `dx: test: not finished: <labels>`. The rest works as in [`dx build`](build.md#stop-a-build).
