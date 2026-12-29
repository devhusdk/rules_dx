# `dx bench`

Use `dx bench` to run your benchmarks and catch a change that makes code slower.

```sh
dx bench //...
dx bench --release //app:parse_bench
dx bench --compare main --max-regression=20
dx bench //app:parse_bench -- --test_env=DX_BENCH_NONCE=1
```

It runs the tests tagged `dx-bench` and prints the numbers each one reports.

## Usage

```text
dx bench [--offline] [--platform <name>] [--debug|--release] [--compare <path|ref>] [--max-regression <pct>] [--here] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                               |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `--offline`                                                                            | Downloads nothing. Uses only what [`dx fetch`](fetch.md) fetched.                          |
| `--platform <name>`                                                                    | Builds for another [platform](build.md#platforms) your machine can run.                    |
| `--debug`, `--release`                                                                 | Picks the [build mode](build.md#build-modes).                                              |
| `--compare <path\|ref>`                                                                | [Compares](#compare-with-a-baseline) with a `dx-bench/v1` file, or a branch's CI artifact. |
| `--max-regression <pct>`                                                               | With `--compare`, exits `1` when a result is slower by more than this.                     |
| `--here`                                                                               | Uses the current directory tree.                                                           |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                     |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                    |

There is no `--timings`; use `dx test --timings`.

## Scopes

Labels, patterns, files or directories, as in [`dx test`](test.md). None means `//...`. Only `dx-bench` tests run, and a `manual` one only when you name its label. See [Scope defaults](scope-defaults.md).

## How it runs

Each benchmark runs once, alone, with `DX_BENCH=1`, `DX_BENCH_HOST=<os>-<arch>-<cpu model>-<cores>` (no hostname or user) and a 900 second timeout for `small` tests.

Results are cached like test results, per inputs and host class. To measure again, change the nonce:

```sh
dx bench //app:parse_bench -- --test_env=DX_BENCH_NONCE=$(date +%s)
```

Options after `--` that change how often or whether tests run (`--runs_per_test`, `--cache_test_results`, `--nocache_test_results`, `--local_test_jobs`), and `dx test`'s protected flags, exit `2`.

`dx test //...` also runs these, as plain tests: `<lang>_bench` targets just run once without measuring. Exceptions: `php_bench` calls each benchmark twice (and ignores `#[Assert]` time limits), and `d_bench` and `zig_bench` time themselves, so let them loop once unless `DX_BENCH` is `1`.

## Write a benchmark

Tag any test `dx-bench` and have it write `$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json`:

```starlark
shell_test(
    name = "parse_bench",
    srcs = ["parse_bench.sh"],
    tags = ["dx-bench"],
)
```

```json
{
  "schema": "dx-bench/v1",
  "results": [
    {
      "name": "parse",
      "unit": "ms",
      "mean": 1.2,
      "stddev": 0.1,
      "iterations": 50
    }
  ]
}
```

A missing or invalid file fails the run.

### `<lang>_bench` macros

Each declares `<name>` as a `dx-bench` test with `size = "small"` by default, and may build your code as a private `<name>_bin`. The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) names the macro for each language.

| Macro (from `//<lang>:defs.bzl`)       | You write                                                                                                                                                     | Unit                         |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| `go_bench(name, srcs, embed)`          | `Benchmark*` functions. Gazelle adds `<name>_bench` next to the `go_test`.                                                                                    | `ns/op`, `B/op`, `allocs/op` |
| `rust_bench`                           | A criterion or `#[bench]` target. Gazelle turns `[[bench]]` with `harness = false` into one.                                                                  | `ns/iter`                    |
| `d_bench(name, srcs)`                  | A program that writes `dx-bench.json` itself.                                                                                                                 | yours                        |
| `javascript_bench`, `typescript_bench` | A default-exported [tinybench](https://github.com/tinylibs/tinybench) `Bench`. List `tinybench` in the root `package.json` or set `node_modules`.             | ms                           |
| `perl_bench`                           | A script calling `DxBench::run_benchmarks([name => sub { ... }, ...])`.                                                                                       | seconds per call             |
| `ruby_bench`                           | `DxBench.run { \|x\| x.report("name") { ... } }` (benchmark-ips, no Gemfile entry needed).                                                                    | seconds per call             |
| `dart_bench`                           | A program calling `runBenchmarks([...])` from `package:dx_bench` with `BenchmarkBase` objects.                                                                | seconds per run              |
| `php_bench`                            | phpbench files, one class per file named like it, with `#[Revs]` and `#[Iterations]`.                                                                         | seconds per revolution       |
| `flutter_bench`                        | A `testWidgets` that awaits `runAsyncBenchmarks([...])` from `package:dx_bench`. Add `@dx_dart_bench_deps//:benchmark_harness` to `deps`. Runs in debug mode. | seconds per run              |
| `fortran_bench(name, srcs)`            | A program calling `dx_benchmark("name", routine)` from `use dx_bench`, with a module subroutine that takes no arguments.                                      | seconds per call             |
| `rego_bench(name, srcs)`               | Rego `test_` rules; `opa test --bench` times each one. Add `data` and `deps` as for `rego_test`.                                                              | `ns/op`, `B/op`, `allocs/op` |
| `powershell_bench`                     | A script calling `Invoke-DxBench @{ name = { ... } }`.                                                                                                        | seconds per call             |

## Compare with a baseline

```sh
dx bench --compare .cache/dx/bench/last.json
dx bench --compare main --max-regression=20
```

Compare runs of the same build mode. A file is a `dx-bench.json` or a merged `last.json`. Anything else is a branch name: dx downloads the newest `dx-bench-<platform>` artifact a workflow run on it uploaded. Set `GITHUB_TOKEN` or `GH_TOKEN`; the repository comes from `GITHUB_REPOSITORY` or `origin`. Set `DX_BENCH_ARTIFACT_SUFFIX` when the artifact name ends in a suffix, such as `-second`. With `--offline` only a file works.

A regression is slower than baseline by more than `<pct>` percent and by more than two standard deviations, or a `B/op`/`allocs/op` going from 0 to above 0. Each prints `bench_regression`. With `--max-regression`, each result without a baseline prints a `no baseline` line on stderr. If the baseline has results but none of yours is among them, dx exits `1` with `bench_compare`.

## Output

Text prints a table per target with `name`, `mean`, `stddev`, `unit` (plus `baseline` and `delta %` with a baseline). JSON has a `benchmark` event per target with `results` (`name`, `mean`, `stddev`, `unit`, `iterations`, and `baseline`, `delta_pct`). A run that exits `0` writes `.cache/dx/bench/last.json`; a failed run keeps the previous one. If Bazel skips every benchmark, dx exits `0`, says so and keeps the previous one. If no benchmark passes for any other reason, dx exits `1` with `bench_results`. There are no reports.

A workspace without benchmarks exits `0` with `the workspace has no test tagged dx-bench`; a narrower scope without them fails with `no_tests`. Unbuildable ones are [skipped](build.md#skipped-targets).

## Exit codes

| Code         | Meaning                                                                                |
| ------------ | -------------------------------------------------------------------------------------- |
| `0`          | Success, or the workspace has no benchmarks.                                           |
| `1`          | Failure, `bench_regression`, `bench_compare`, or a missing or invalid `dx-bench.json`. |
| `2`          | Usage, scope or owner error.                                                           |
| `3`          | A benchmark test failed.                                                               |
| `4`          | No `dx-bench` test in the scope you named (`no_tests`).                                |
| `36`         | Infrastructure failure, such as GitHub refusing to list or download the baseline.      |
| Bazel's code | Bazel failed.                                                                          |
