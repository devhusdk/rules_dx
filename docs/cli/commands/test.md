# Test

Use `dx test` to run your tests and see which fail and why.

```sh
dx test
dx test //pkg/...
dx test src/lib.rs
dx test //pkg:parser_test -- --test_filter=case_name
dx test --plan-only src/lib.rs
dx test --report junit=junit.xml //...
```

To see which lines your tests run, use [`dx coverage`](coverage.md).

## Usage

```text
dx test [--offline] [--here] [--plan-only] [--platform <name>] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                        |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `--offline`                                                                            | Downloads nothing. Uses only what [`dx fetch`](fetch.md) or an earlier run fetched. |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                   |
| `--plan-only`                                                                          | Prints the targets that would run and runs nothing. Needs a scope.                  |
| `--platform <name>`                                                                    | Builds the tests for another [platform](build.md#platforms).                        |
| `--debug`, `--release`                                                                 | Picks the [build mode](build.md#build-modes).                                       |
| `--timings`                                                                            | Prints [where the time went](build.md#timings).                                     |
| `--report junit\|results\|failures=<path>`                                             | Writes a [report](#reports). Repeatable. `-` is stdout.                             |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                              |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                             |

Bazel options go after `--`. See [Bazel options](build.md#bazel-options).

## Scopes

With no scope, dx tests `//...`. See [Scope defaults](scope-defaults.md).

- A file runs the tests in its package, not tests elsewhere that depend on it. `--plan-only` shows what would run.
- A test tagged `manual` runs for a file only when the test itself uses the file.
- A target that doesn't build doesn't stop the run: the other tests still run, and `dx test` exits non-zero. To stop at the first build error, pass `-- --nokeep_going`.
- Only the tests and what they need are built. To build everything in the scope, pass `-- --nobuild_tests_only`.
- Tests that don't fit the platform are [skipped](build.md#skipped-targets).

A workspace without tests prints `the workspace has no test targets`, writes your reports and exits `0`. A narrower scope without tests fails with `no_tests`, and so does a test filter such as `--test_tag_filters` that removes every test. Both exit `4`.

## Output

Each failed test prints as soon as it finishes, with up to three failed cases, the log path and the end of the log:

```text
dx: failed: //pkg:parser_test: case_a, case_b, case_c and 1 more (log: <path>/test.log)
  case_d: expected 3, got 4
  FAILED: 4 of 5 cases
```

You get a progress line every 60 seconds, and `dx: flaky success (passed after retry): <label>` for retried passes. Build failures and the closing lines look as in [`dx build`](build.md#output).

With `--output json` you get the events of `dx build` plus a `test_outcome` event for each result that didn't plainly pass:

- `status`, such as `failed`, `timeout` or `passed_after_retry`;
- `log_path` and `log_tail`;
- `outputs_path`, with `-- --zip_undeclared_test_outputs`, a zip of what the test wrote to its outputs directory;
- `failing_cases` (up to 10, with `name`, `status` and, when known, `classname`, `message`, `path`, `line`) and `failing_cases_omitted`.

The passed, failed and skipped counts are in `command_finished`.

## Reports

| Report     | Content                                                                          |
| ---------- | -------------------------------------------------------------------------------- |
| `junit`    | JUnit XML, which most CI systems read.                                           |
| `results`  | JSON with every test result.                                                     |
| `failures` | JSON with what failed to build. See [Failures report](build.md#failures-report). |

With `--output json` and no `results` report, the results go to `.cache/dx/results.json`. See [Reports](README.md#reports) for how to name a file.

### Results report

The file has `record_version`, `run_id`, `exit_code` (Bazel's), `complete` and `results`. Each result has `target`, `status`, `shard` and, when known, `duration_ms`, `log_path`, `cases` (passed ones too), `size` and `timeout_seconds`. A cached result keeps the duration of the run that produced it.

## Exit codes

| Code         | Meaning                                                                                                              |
| ------------ | -------------------------------------------------------------------------------------------------------------------- |
| `0`          | All tests passed, or the workspace has no tests.                                                                     |
| `1`          | Incomplete test results, or dx could not start the run or write a report.                                            |
| `2`          | A usage or scope error, or a file that no target uses.                                                               |
| `3`          | Tests failed.                                                                                                        |
| `4`          | A file, label or pattern without tests, or a test filter removed every test.                                         |
| `36`         | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace. |
| Bazel's code | Bazel failed in another way, for example a target does not build.                                                    |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

A test sees only the files its target declares. When a Python or Node.js test cannot open a file that is in the repository, the `next:` line names the `data` entry to add.

## Run some cases of a test

```sh
dx test //pkg:parser_test -- --test_filter=case_name
dx test //pkg:parser_test -- --test_arg=<arg>
```

Each test framework decides how to read `--test_filter`. For C# and F#, NUnit and xunit_v2 take a regular expression on `Namespace.Class#method`. xunit takes names, with `^`, `$` and `|`. ExUnit takes a regular expression on the test name. EUnit takes a test function name, as `name` or `module:name`. Common Test takes case names. Rust's own harness ignores it, so dx also passes it to the test program when every test in the scope is a `rust_test` on that harness (or a `native_test` wrapping one). Name the Rust test, not a wide pattern. Commands that run no tests reject `--test_arg` with exit code `2`.

## Flaky tests

A test runs once, or up to three times if it sets `flaky = True`. To retry another test, pass `-- --flaky_test_attempts=3`. A pass after a retry is `passed_after_retry` and doesn't fail the run.

## Tests that did not run

A test skipped for the platform is in the `targets_skipped` notice and is `skipped` in the `results` report. A test removed by a tag or size filter is `filtered`, with a `tests_filtered` notice.

## Stop a test run

Ctrl-C, `SIGTERM` and `SIGHUP` stop the run. dx prints the progress and `dx: test: not finished: <labels>`, then stops as [`dx build`](build.md#stop-a-build) does.
