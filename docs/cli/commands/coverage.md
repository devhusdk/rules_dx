# Coverage

Use `dx coverage` to run your tests and see which lines of your code they reach.

```sh
dx coverage
```

This runs every test in the workspace and prints the share of lines covered and the files with the least coverage. Name a target, a directory or a file to measure less:

```sh
dx coverage //pkg/...
```

More examples:

```sh
dx coverage --here
dx coverage src/lib.rs
dx coverage --plan-only src/lib.rs
dx coverage --report lcov=lcov.info
dx coverage --fail-on error //pkg/...
```

To fail when coverage is too low, [set a minimum](#coverage-minimums). To run tests without measuring, use [`dx test`](test.md).

## Usage

```text
dx coverage [--offline] [--here] [--plan-only] [--platform <name>] [--timings] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                                             |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `--offline`                                                                            | Downloads nothing. Uses only what an earlier run of the command downloaded. [`dx fetch`](fetch.md) does not download the coverage tools. |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                                        |
| `--plan-only`                                                                          | Prints the targets that would run, one per line, and runs nothing. Needs a scope.                                                        |
| `--platform <name>`                                                                    | Builds for this [platform](build.md#platforms) instead of your machine.                                                                  |
| `--timings`                                                                            | Prints [where the time went](build.md#timings).                                                                                          |
| `--fail-on info\|warning\|error`                                                       | Default `warning`. `error` accepts [tests that cannot measure coverage](#tests-that-cannot-measure-coverage).                            |
| `--report lcov\|sources\|results\|failures=<path>`                                     | Writes a [report](#reports). Repeatable. `-` is stdout.                                                                                  |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                                                   |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                                                  |

`dx coverage` has no `--debug` or `--release`. It uses no [build mode](build.md#build-modes), so the options of a mode do not change the lines it counts.

Put Bazel options after `--`. See [Bazel options](build.md#bazel-options). `--test_filter` and `--test_arg` work as in [`dx test`](test.md#run-some-cases-of-a-test).

## Scopes

A scope is a Bazel target, a pattern, a file or a directory. A target is one thing Bazel can build or run, with a label such as `//pkg:parser_test`. A pattern such as `//pkg/...` means every target in the directory `pkg` and below it. With no scope, dx measures `//...`, the whole workspace.

- A file runs the same tests as in [`dx test`](test.md#scopes).
- A pattern also builds the targets that are not tests, except those marked `testonly`. Those build when a test needs them.
- Targets that do not fit the platform are [skipped](build.md#skipped-targets).

See [Scope defaults](scope-defaults.md).

## Output

dx prints failed tests and progress as in [`dx test`](test.md#output). When the tests are done, it prints the total and up to ten files with the least coverage:

```text
dx: coverage 83.4% (1204/1444 lines)
dx: least covered files:
   12.5%  1/8  pkg/config.rs
   50.0%  20/40  pkg/parser.rs
```

With a [minimum](#coverage-minimums), the line about the minimum has the total instead. A `coverage sources` line counts the lines and files dx measured, excluded and could not measure.

JSON emits the events of `dx test` and a `coverage` event with the totals, such as `covered_lines` and `eligible_lines`, and `status`: `pass` or `fail`.

## Reports

| Report     | Content                                                                                                       |
| ---------- | ------------------------------------------------------------------------------------------------------------- |
| `lcov`     | LCOV, which most coverage tools read. The hits of tests that report the same path are added up in one record. |
| `sources`  | JSON with how dx counted each source file.                                                                    |
| `results`  | JSON with every test result. See [Results report](test.md#results-report).                                    |
| `failures` | JSON with what failed to build. See [Failures report](build.md#failures-report).                              |

With `--output json` and no `results` report, dx writes the results to `.cache/dx/results.json`. See [Reports](README.md#reports) for how to name a file.

In the `sources` report, `owned` gives each source file one of these values:

| Value         | Meaning                                                        |
| ------------- | -------------------------------------------------------------- |
| `eligible`    | Its lines count.                                               |
| `support`     | It does not count, for example because it is test code.        |
| `excluded`    | [Markers](#exclude-code-from-coverage) exclude the whole file. |
| `unsupported` | dx does not measure this kind of file.                         |
| `absent`      | It should count, but no test reported it.                      |

The `data` of a test is test code. For a `javascript_test`, the JavaScript and TypeScript libraries that `data` lists count as production code, unless they are `testonly`. A library that only another library depends on does not count.

`absent` lists the absent files again. `orphans` lists the tracked files no target owns. `errors` has the messages. `candidate` has the Git commit and whether there were uncommitted changes. `covered_lines` and `eligible_lines` are the totals, and `lines` has both numbers for each measured file. `minimum` is `coverage_min`, and `status` is `pass` or `fail`, as in the `coverage` event.

## Exit codes

| Code         | Meaning                                                                                                                             |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | The tests passed and coverage meets the minimums.                                                                                   |
| `1`          | Coverage below a minimum, a test that cannot measure coverage, incomplete results, or dx could not start the run or write a report. |
| `2`          | A usage or scope error, or a file that no target uses.                                                                              |
| `3`          | Tests failed.                                                                                                                       |
| `4`          | No tests in the scope.                                                                                                              |
| `36`         | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace.                |
| Bazel's code | Bazel failed in another way, for example because a target does not build.                                                           |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

## Coverage minimums

Set the minimums in `MODULE.bazel`. No flag sets them. `dx coverage` and [`dx check --coverage`](check.md) both read them, and `dx check --no-coverage-min` reports `coverage_min` without failing on it:

```starlark
dx.settings(
    coverage_min = 80,
    coverage_min_changed_lines = 90,
)
```

See [`dx.settings`](config.md#dxsettings) for every setting.

### All lines

`coverage_min` is the lowest percent of lines your tests must reach. It counts the production sources of the targets in the scope and of what they depend on, also outside your patterns. Test code does not count.

A pass prints `dx: coverage 83.38% (1204/1444 lines) meets minimum 80% on <platform>`, with the platform it measured, such as `linux_x86_64`. Too little coverage exits `1` with `coverage_below_minimum`, and so does a scope with no lines to count.

With `coverage_min` set, these `coverage_sources_incomplete` problems also fail the run. Without it, they are warnings:

- A production source that no test reported.
- A path in the coverage data that no target owns.
- An [exclusion marker](#exclude-code-from-coverage) that is not valid or not needed.
- On a run of the whole workspace (`//...`), a source file in Git that no target owns. Add it to a target or delete it.

### Sources no test reported

An unreported source is a problem when it is in a package of your scope. With `//pkg/...`, an unreported source of a dependency in another package is not. Neither are sources with nothing to measure here:

- C and C++ headers, and TypeScript `.d.ts` files.
- Rust and Go files without functions.
- Rust code under a `cfg` that is false on this platform, and module files that every `mod` line puts under such a `cfg`. Measure those on the other platform.
- Go files that a `//go:build` line or a file name ending such as `_windows.go` leaves out on this platform. A file whose build line depends on another tag, such as your own, is still a problem.

### Changed lines

`coverage_min_changed_lines` is the lowest percent of the lines you added that your tests must reach. It counts the lines since your branch left the default branch, including uncommitted and untracked files. The default branch is `origin/HEAD`, else `main` or `master`.

- Below the minimum, the run exits `1` with `changed_line_coverage_below_minimum`. Text output then also prints `changed_line_uncovered: <path>:<line>` for each added line that no test reached.
- A changed source that is missing from the coverage data fails with `changed_line_coverage_incomplete`.
- When dx cannot find the base in the Git history, for example in a shallow clone, it fails with `changed_line_coverage_unavailable`.
- A change without lines to measure passes.

## Tests that cannot measure coverage

Some tests have no coverage tool on some platforms. rules_dx tags them `dx-no-coverage-collector`, and `dx coverage` then fails with `no_coverage_collector`. You can:

- Accept them all with `--fail-on error`. dx prints one line per language with the number of tests.
- Tag one test `no-coverage`. The `.dx/bazelrc` preset leaves tests with this tag out. `dx check --coverage` runs them without coverage.
- Leave them all out with this line in `.bazelrc`:

```text
coverage --test_tag_filters=-no-coverage,-dx-no-coverage-collector
```

When every test passes and none of them reports a line, for example because the scope has only shell tests, dx prints `coverage_empty`, and the LCOV report is empty.

Zig and Fortran depend on the platform:

| Language | Linux                                                                    | macOS and Windows     |
| -------- | ------------------------------------------------------------------------ | --------------------- |
| Zig      | Measured with kcov, where rules_dx has a kcov release for the processor. | Measured with sancov. |
| Fortran  | Measured with kcov, where rules_dx has a kcov release for the processor. | Not measured.         |

For both, the sources of the libraries in `deps` and of the test itself are in the LCOV.

The preset also sets `coverage --instrument_test_targets`, so production sources that a test compiles itself are measured.

## Exclude code from coverage

Mark one line with `LCOV_EXCL_LINE`. Put a block between `LCOV_EXCL_START` and `LCOV_EXCL_STOP`.

```text
let value = parse(input)?; // LCOV_EXCL_LINE - reason: input is fixed, issue: 42
```

Each marker, also `LCOV_EXCL_STOP`, needs both of these on its own line or the line before:

- `reason: <text>`. The text runs to the end of the line and has at most 120 characters.
- `issue: <text>`, where the text has a digit.

Write the marker in a comment of the file's language:

| Comment | Languages                                                                                                |
| ------- | -------------------------------------------------------------------------------------------------------- |
| `//`    | Rust, Go, JavaScript, TypeScript, Java, Kotlin, Scala, C#, F#, D, PHP, Zig, Swift, Dart, C, C++ and CUDA |
| `#`     | Python, Ruby, Perl, PowerShell, Julia and Elixir                                                         |
| `%`     | Erlang                                                                                                   |
| `--`    | Haskell and Lua                                                                                          |
| `(* *)` | OCaml                                                                                                    |
| `!`     | Fortran                                                                                                  |

CUDA coverage measures host code only. Kernels run on the GPU and show as unreached, so put their bodies between `LCOV_EXCL_START` and `LCOV_EXCL_STOP`.

A marker that covers no measured line is a problem, and so are markers that exclude every measured line of a file. With `coverage_min` set, both fail the run. In Rust, a marker on code that this platform does not compile is fine.

## Stop a coverage run

Ctrl-C, `SIGTERM` and `SIGHUP` stop the run. dx first prints the progress line with `(interrupted)`, then `dx: coverage: not finished: <labels>`. The rest works as in [`dx build`](build.md#stop-a-build).
