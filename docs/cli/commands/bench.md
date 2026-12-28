# `dx bench`

Use `dx bench` to run your benchmarks, see their numbers, and catch a change that makes code slower.

```sh
dx bench //...
dx bench --release //app:parse_bench
dx bench //app:parse_bench --output=json
dx bench --compare main --max-regression=20
dx bench //app:parse_bench -- --test_env=DX_BENCH_NONCE=1
```

`dx bench` runs the tests tagged `dx-bench` and prints the numbers each one reports. A _test_ here is a Bazel test target. A _tag_ is a word in the target's `tags` list.

## Usage

```text
dx bench [--offline] [--platform <name>] [--debug|--release] [--compare <path|ref>] [--max-regression <pct>] [--here] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                             | What it does                                                                                                                      |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `--offline`                      | Download nothing. Use only what [`dx fetch`](fetch.md) fetched.                                                                   |
| `--platform <name>`              | Build for this [platform](build.md#platforms). Your machine must be able to run the benchmark.                                    |
| `--debug`                        | Compile with the `dx_build_debug` [build mode](build.md#build-modes).                                                             |
| `--release`                      | Compile with the `dx_build_release` [build mode](build.md#build-modes). No flag uses `dx_build_dev`.                              |
| `--compare <path\|ref>`          | Compare with a `dx-bench/v1` file, or with the newest `dx-bench` artifact CI uploaded on a branch. With `--offline`, only a file. |
| `--max-regression <pct>`         | With `--compare`: exit `1` when a result is slower than its baseline by more than this percent.                                   |
| `--here`                         | Use the current directory tree: `//path/...`, or `//...` at the workspace root.                                                   |
| `-o, --output text\|json`        | Choose the output format.                                                                                                         |
| `--workspace <dir>`              | Use this workspace directory.                                                                                                     |
| `-q, --quiet`                    | Hide summaries.                                                                                                                   |
| `-v, --verbose`                  | Show more logs.                                                                                                                   |
| `--color auto\|always\|never`    | Set color output.                                                                                                                 |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                                        |

`dx bench` has no `--timings`. To see where the build time goes, run the same tests with `dx test --timings`.

## Scopes

A scope is a label such as `//app:parse_bench`, a pattern such as `//pkg/...`, or a workspace file or directory. `//...` means every target in the workspace. With no scope, `dx bench` uses `//...`. Only tests tagged `dx-bench` inside the scope run. A test tagged `manual` runs only when a scope names its label, not when a pattern such as `//...` or `:all` matches it.

`--here` cannot be combined with a scope. Scopes work as in `dx test`. Read [Scope defaults](scope-defaults.md) for details.

## How it runs

`dx bench` runs each `dx-bench` test once, alone. It passes Bazel `--runs_per_test=1 --local_test_jobs=1 --test_output=errors --test_env=DX_BENCH=1 --test_env=DX_BENCH_HOST=<host> --test_timeout=900,-1,-1,-1`. The last flag gives a `small` benchmark 900 seconds, so set `timeout` yourself only when it needs more.

`<host>` is `<os>-<arch>-<cpu model>-<cores>`, for example `linux-x86_64-amd-epyc-7b13-16`. It holds no hostname, user name, or path.

Bazel caches bench results like test results. A cached result is reused only for the same inputs on the same host class, and Bazel prints `(cached)` for it. To measure again with unchanged inputs, pass a new nonce:

```sh
dx bench //app:parse_bench -- --test_env=DX_BENCH_NONCE=$(date +%s)
```

Bazel options after `--` are passed on. Options that change how often, how many, or whether cached tests run (`--runs_per_test`, `--cache_test_results`, `--nocache_test_results`, `--local_test_jobs`), and the protected flags of `dx test`, exit `2`.

`dx test //...` also runs `dx-bench` tests, as plain tests. Each `<lang>_bench` target then runs each benchmark once, to prove that it works, and does not measure it. Three of them differ:

- `php_bench` calls each benchmark twice, because phpbench needs a warmup call. It ignores the time limits in `#[Assert]`.
- The program of a `d_bench` or `zig_bench` target times itself, so it measures here too. To keep `dx test` quick, let the program run its loop once unless the environment variable `DX_BENCH` is `1`.

## Write a benchmark

Tag any test `dx-bench`:

```starlark
shell_test(
    name = "parse_bench",
    srcs = ["parse_bench.sh"],
    tags = ["dx-bench"],
)
```

Each test writes `$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json`:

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

A test that passes but writes no `dx-bench.json`, or an invalid one, fails the run.

### `<lang>_bench` macros

Each `<lang>_bench` macro declares `<name>` as the `dx-bench` test and adds `dx-bench` to `tags`. `size` defaults to `small`. The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) names the macro of each language.

Some macros build your code as a separate private target, `<name>_bin`. They pass test attributes such as `size`, `timeout`, `env`, `args`, `data`, `flaky` and `shard_count` to `<name>`, and all other attributes to `<name>_bin`. Both get `target_compatible_with` and `deprecation`. A bench target is always `testonly`, so `testonly = False` is an error.

### Per language

- **Go:** `go_bench(name, srcs, embed = ...)` from `//go:defs.bzl` runs the `Benchmark*` functions with `-test.bench=. -test.benchmem`. Each `ns/op`, `B/op` and `allocs/op` column becomes one result named `<Benchmark> <unit>`. The Go gazelle extension adds `<name>_bench` next to the `go_test` when a test file declares a `Benchmark*` function.
- **Rust:** `rust_bench` from `//rust:defs.bzl` runs a criterion or `#[bench]` target with `--output-format bencher`. Each benchmark becomes one result named `<benchmark> ns/iter`. Gazelle turns `[[bench]]` entries with `harness = false` into `rust_bench` targets.
- **D:** `d_bench(name, srcs)` from `//d:defs.bzl` is a `d_binary` that writes `dx-bench.json` itself, usually from `std.datetime.stopwatch.benchmark`.
- **JavaScript and TypeScript:** `javascript_bench(name, srcs)` from `//javascript:defs.bzl` and `typescript_bench` from `//typescript:defs.bzl` run a [tinybench](https://github.com/tinylibs/tinybench) `Bench` that `main` (`<name>.js`, `.mjs`, `.cjs`, `.ts`, `.mts` or `.cts` in `srcs`, else the single source) exports as its default export. Each task becomes one row, in milliseconds. List `tinybench` in the root `package.json`, or set `node_modules` to the packages of another one. `typescript_bench` also takes the `typescript_test` attributes such as `deps` and `tsconfig`.
- **Perl:** `perl_bench` from `//perl:defs.bzl` is a `perl_test` whose script calls `DxBench::run_benchmarks([name => sub { ... }, ...])`. It times each sub with the core `Benchmark` module and reports seconds per call.
- **Ruby:** `ruby_bench` from `//ruby:defs.bzl` takes `main`, a script (`<name>.rb`, else the single source) that calls `DxBench.run { |x| x.report("name") { ... } }` with the benchmark-ips API. rules_dx ships the pinned benchmark-ips gem, so you need no Gemfile entry. Results are in seconds per call.
- **Dart:** `dart_bench` from `//dart:defs.bzl` takes `main`, a program that calls `runBenchmarks([...])` from `package:dx_bench` with benchmark_harness `BenchmarkBase` objects. The pinned benchmark_harness comes from the `@dx_dart_bench_deps` hub of rules_dx. Results are in seconds per run.
- **PHP:** `php_bench` from `//php:defs.bzl` takes `srcs`: phpbench files with one class per file, named like the file, with `#[Revs]` and `#[Iterations]` attributes. rules_dx ships the pinned phpbench phar and runs it on the pinned PHP. Results are in seconds per revolution.

## Compare with a baseline

```sh
dx bench --compare .cache/dx/bench/last.json
dx bench --compare main --max-regression=20
```

Compare runs of the same build mode. A baseline does not record its mode.

`--compare <path|ref>` reads a `dx-bench/v1` file: one test's `dx-bench.json` or a merged `last.json`. A relative path starts at the workspace root.

A value that is not a file is a branch name. `dx bench` asks the GitHub API for the newest `dx-bench-<platform>` artifact that a workflow run on that branch uploaded, and downloads it. It reads `last.json` from the artifact, else the first JSON file in it. Set `GITHUB_TOKEN` or `GH_TOKEN`. Set `DX_BENCH_ARTIFACT_SUFFIX` when the artifact name ends in a suffix, such as `-second`. The repository comes from `GITHUB_REPOSITORY` or the `origin` remote. When GitHub refuses a request, dx exits `36` with `bench_compare`. With `--offline`, a branch name exits `2`, because the artifact is a download.

With a baseline, the text table gains `baseline` and `delta %` columns. JSON adds `baseline` and `delta_pct` to each result of a `benchmark` event that the baseline covers.

`--max-regression <pct>` needs `--compare`. Without it, dx exits `2`. A result is a regression when it is slower than its baseline by more than `<pct>` percent and by more than two standard deviations (the larger stddev of the two). A `B/op` or `allocs/op` result that goes from 0 to more than 0 is also a regression. Each regression prints a `bench_regression` line on stderr, and the run exits `1`.

With `--max-regression`, each result without a baseline prints a `no baseline` line on stderr. When the baseline has results but none of yours is among them, the run prints `bench_compare` and exits `1`.

## Output

- Text prints one table per target with `name`, `mean`, `stddev` and `unit`.
- `--output=json` prints one event per line: `command_started`, one `benchmark` event per target, and `command_finished`. A `benchmark` event has `target` and `results`, with `name`, `mean`, `stddev`, `unit` and `iterations` for each result. The [stream rules](README.md#output) apply.
- When the run exits `0`, both modes write the merged document to `.cache/dx/bench/last.json`. A failed run keeps the previous file.
- A missing or invalid `dx-bench.json` prints a `bench_results` line on stderr. JSON also has an `error` event for it, as for each `bench_regression`.
- In a workspace without benchmarks, text prints `the workspace has no test tagged dx-bench` on stderr and JSON has a `workspace_without_benchmarks` notice. Both modes write a document without targets, and dx exits `0`. A narrower scope without benchmarks fails with `no_tests`.
- Benchmarks that cannot build for the platform are [skipped](build.md#skipped-targets), and dx says how many.
- `dx bench` writes no reports.

## Exit codes

| Code         | Meaning                                                                                                                       |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success, or the workspace has no benchmarks.                                                                                  |
| `1`          | Operational failure, `bench_regression`, a baseline dx cannot use (`bench_compare`), or a missing or invalid `dx-bench.json`. |
| `2`          | Usage, scope, or owner error.                                                                                                 |
| `3`          | A benchmark test failed.                                                                                                      |
| `4`          | No `dx-bench` test in the scope you named (`no_tests`).                                                                       |
| `36`         | Infrastructure failure, such as GitHub refusing to list or download the baseline (`bench_compare`).                           |
| Bazel's code | Bazel failed. dx keeps Bazel's exit code.                                                                                     |
