# Coverage

Use `dx coverage` to run your tests and see which lines of your code they reach.

```sh
dx coverage
dx coverage //pkg/...
dx coverage src/lib.rs
dx coverage --report lcov=lcov.info
dx coverage --fail-on error //pkg/...
```

It prints the share of lines covered and the least covered files. To fail when that is too low, [set a minimum](#coverage-minimums). To run tests without measuring, use [`dx test`](test.md). To measure as part of your other checks, use [`dx check --coverage`](check.md).

## Usage

```text
dx coverage [--offline] [--here] [--plan-only] [--platform <name>] [--timings] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                                 |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `--offline`                                                                            | Downloads nothing. Uses only what an earlier coverage run downloaded; [`dx fetch`](fetch.md) doesn't get the coverage tools. |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                            |
| `--plan-only`                                                                          | Prints the targets that would run and runs nothing. Needs a scope.                                                           |
| `--platform <name>`                                                                    | Builds for another [platform](build.md#platforms).                                                                           |
| `--timings`                                                                            | Prints [where the time went](build.md#timings).                                                                              |
| `--fail-on info\|warning\|error`                                                       | Default `warning`. `error` accepts [tests that cannot measure coverage](#tests-that-cannot-measure-coverage).                |
| `--report lcov\|sources\|results\|failures=<path>`                                     | Writes a [report](#reports). Repeatable. `-` is stdout.                                                                      |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                                       |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                                      |

There is no `--debug` or `--release`, so [build modes](build.md#build-modes) don't change the lines counted. Bazel options go after `--`, and `--test_filter` works as in [`dx test`](test.md#run-some-cases-of-a-test).

## Scopes

With no scope, dx measures `//...`. A file runs the same tests as in [`dx test`](test.md#scopes). A pattern also builds non-test targets, except `testonly` ones. Targets that don't fit the platform are [skipped](build.md#skipped-targets). See [Scope defaults](scope-defaults.md).

## Output

Failed tests and progress print as in [`dx test`](test.md#output). Then:

```text
dx: coverage 83.4% (1204/1444 lines)
dx: least covered files:
   12.5%  1/8  pkg/config.rs
   50.0%  20/40  pkg/parser.rs
```

With `--output json` you get the events of `dx test` and a `coverage` event with totals such as `covered_lines` and `eligible_lines`, and `status` (`pass` or `fail`).

## Reports

| Report     | Content                                                                                       |
| ---------- | --------------------------------------------------------------------------------------------- |
| `lcov`     | LCOV for all tests, the format most coverage tools read. Hits for the same path are added up. |
| `sources`  | JSON with how dx counted each source file.                                                    |
| `results`  | JSON with every test result. See [Results report](test.md#results-report).                    |
| `failures` | JSON with what failed to build. See [Failures report](build.md#failures-report).              |

With `--output json` and no `results` report, the results go to `.cache/dx/results.json`. See [Reports](README.md#reports) for how to name a file.

In `sources`, `owned` gives each file one of these:

| Value         | Meaning                                                |
| ------------- | ------------------------------------------------------ |
| `eligible`    | Its lines count.                                       |
| `support`     | It doesn't count, for example test code.               |
| `excluded`    | [Markers](#exclude-code-from-coverage) exclude it all. |
| `unsupported` | dx doesn't measure this kind of file.                  |
| `absent`      | It should count, but no test reported it.              |

The report also has `absent`, `orphans` (tracked files no target owns), `errors`, `candidate` (Git commit and whether it was dirty), `covered_lines`, `eligible_lines`, `lines` per file, `minimum` and `status`.

A test's `data` counts as test code. The exception is a `javascript_test`, whose JavaScript and TypeScript libraries in `data` count as production code unless `testonly`.

## Exit codes

| Code         | Meaning                                                                                                                             |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | The tests passed and coverage meets the minimums.                                                                                   |
| `1`          | Coverage below a minimum, a test that cannot measure coverage, incomplete results, or dx could not start the run or write a report. |
| `2`          | A usage or scope error, or a file that no target uses.                                                                              |
| `3`          | Tests failed.                                                                                                                       |
| `4`          | No tests in the scope.                                                                                                              |
| `36`         | dx could not read a path in the scope, or create its temporary directory or the directory for the `--timings` trace.                |
| Bazel's code | Bazel failed in another way, for example a target does not build.                                                                   |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

## Coverage minimums

Set them in `MODULE.bazel`; no flag does. `dx coverage` and [`dx check --coverage`](check.md) read them, and `dx check --no-coverage-min` reports `coverage_min` without failing on it.

```starlark
dx.settings(
    coverage_min = 80,
    coverage_min_changed_lines = 90,
)
```

See [`dx.settings`](config.md#dxsettings).

### All lines

`coverage_min` is the lowest percent of lines your tests must reach. It counts the production sources of the targets in scope and everything they depend on, not test code. Too little coverage, or no lines to count, exits `1` with `coverage_below_minimum`.

With `coverage_min` set, these `coverage_sources_incomplete` problems also fail the run (otherwise they warn):

- A production source in a package of your scope that no test reported.
- A path in the coverage data that no target owns.
- An [exclusion marker](#exclude-code-from-coverage) that is invalid or not needed.
- On `//...`, a source file in Git that no target owns. Add it to a target or delete it.

Some files never count as unreported: C/C++ headers, `.d.ts` files, Rust and Go files without functions, and Rust or Go code that is compiled out on this platform. Measure that on the other platform. A Go file left out by your own build tag is still reported.

### Changed lines

`coverage_min_changed_lines` is the lowest percent of added lines your tests must reach. It counts lines since your branch left the default branch (`origin/HEAD`, else `main` or `master`), including uncommitted and untracked files. A change with nothing to measure passes.

| Error                                 | Why                                                                                     |
| ------------------------------------- | --------------------------------------------------------------------------------------- |
| `changed_line_coverage_below_minimum` | Too few added lines reached. Text output lists `changed_line_uncovered: <path>:<line>`. |
| `changed_line_coverage_incomplete`    | A changed source is missing from the coverage data.                                     |
| `changed_line_coverage_unavailable`   | dx can't find the base in Git history, such as in a shallow clone.                      |

## Tests that cannot measure coverage

Some tests have no coverage tool on some platforms. They are tagged `dx-no-coverage-collector`, and `dx coverage` fails with `no_coverage_collector`. You can:

- Accept them all with `--fail-on error`.
- Tag one test `no-coverage`. The `.dx/bazelrc` preset leaves it out, and `dx check --coverage` runs it without coverage.
- Leave them all out in `.bazelrc`:

```text
coverage --test_tag_filters=-no-coverage,-dx-no-coverage-collector
```

If tests pass but report no lines at all, such as a scope with only shell tests, dx prints `coverage_empty` and the LCOV is empty.

Zig and Fortran are measured with kcov on Linux, on processors rules_dx has a kcov release for. On macOS and Windows, Zig uses sancov and Fortran is not measured.

A Windows program can't measure both Swift and Rust: the two write different profile formats, and the test ends with `number of counters is zero`. Add `features = ["-swift.coverage"]` to each `swift_library` that a Rust target links. The Rust lines are then measured and the Swift lines are not.

## Exclude code from coverage

Mark one line with `LCOV_EXCL_LINE`, or a block with `LCOV_EXCL_START` and `LCOV_EXCL_STOP`:

```text
let value = parse(input)?; // LCOV_EXCL_LINE - reason: input is fixed, issue: 42
```

Every marker, `LCOV_EXCL_STOP` too, needs `reason: <text>` (up to 120 characters, to the end of the line) and `issue: <text with a digit>` on its line or the line before. Write it in a comment:

| Comment | Languages                                                                                                |
| ------- | -------------------------------------------------------------------------------------------------------- |
| `//`    | Rust, Go, JavaScript, TypeScript, Java, Kotlin, Scala, C#, F#, D, PHP, Zig, Swift, Dart, C, C++ and CUDA |
| `#`     | Python, Ruby, Perl, PowerShell, Julia and Elixir                                                         |
| `%`     | Erlang                                                                                                   |
| `--`    | Haskell and Lua                                                                                          |
| `(* *)` | OCaml                                                                                                    |
| `!`     | Fortran                                                                                                  |

CUDA coverage measures host code only, so put kernel bodies between `LCOV_EXCL_START` and `LCOV_EXCL_STOP`.

A marker that covers no measured line, or markers that exclude every line of a file, are problems. In Rust, a marker on code this platform doesn't compile is fine.

## Stop a coverage run

Ctrl-C, `SIGTERM` and `SIGHUP` stop the run. dx prints the progress and `dx: coverage: not finished: <labels>`, then stops as [`dx build`](build.md#stop-a-build) does.
