# `dx fuzz`

Use `dx fuzz` to run your fuzz targets for a set time and keep every crash they find.

A fuzz target feeds random input to your code to find crashes. In Bazel, a target is one thing Bazel builds, and a label names it, such as `//pkg:parser`: the package directory `pkg`, then the target name `parser`.

## Examples

Fuzz one target for the default 60 seconds:

```sh
dx fuzz //pkg:parser
```

Fuzz every target under `pkg/` for five minutes each:

```sh
dx fuzz --budget 5m //pkg/...
```

Fuzz every target in the repository for 90 seconds each, with 4 jobs per runner:

```sh
dx fuzz --budget 90s --jobs 4
```

Replay a crash dx found:

```sh
dx run //pkg:parser_run -- --repro .cache/dx/fuzz/pkg/parser/crash-<hash>
```

## Usage

```text
dx fuzz [--output json] [--offline] [--here] [--budget <duration>] [--jobs <n>] [scope ...]
```

## Flags

| Flag                             | What it does                                                                                                                    |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `--budget <duration>`            | Time budget per target, such as `90`, `90s`, `5m` or `1h`. A bare number is seconds. At most 2147483647 seconds. Default `60s`. |
| `--jobs <n>`                     | Jobs each fuzz runner may use.                                                                                                  |
| `--offline`                      | Download nothing for the build. Use only what [`dx fetch`](fetch.md) fetched.                                                   |
| `--here`                         | Run on the current directory tree.                                                                                              |
| `-o, --output text\|json`        | Choose the output format. Default `text`.                                                                                       |
| `--workspace <dir>`              | Run in this workspace.                                                                                                          |
| `-q, --quiet`                    | Hide summaries.                                                                                                                 |
| `-v, --verbose`                  | Show more logs.                                                                                                                 |
| `--color auto\|always\|never`    | Set color output.                                                                                                               |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                                      |

`dx fuzz` has no `--platform`, `--debug` or `--release`. The fuzz runner runs on your machine, and each fuzz macro sets the compiler options its fuzzer needs.

## Scopes

Pass labels, patterns such as `//pkg/...`, or workspace-relative files or directories. With no scope, `dx fuzz` runs `//...`, the whole repository. `--here` runs the current directory tree instead.

Only targets tagged `dx-fuzz` run. A target tagged `manual` runs only when a scope names its label, not when a pattern such as `//...` or `:all` matches it. Targets in a folder with [`# dx:exclude`](config.md#leave-out-a-folder) are skipped. Targets run one after another.

## Declare a fuzz target

Declare fuzz targets in a `BUILD` file, the file in each package directory that lists its targets. Every `<lang>_fuzz_test` macro has the same shape:

- `<name>` is the `dx-fuzz` target dx runs.
- `<name>_bin` is the private program. `ocaml_fuzz_test` has none: `<name>` holds the source itself.
- `<name>_run` is the runner dx calls.

A fuzz target is not a test, so only `dx fuzz` runs it. `dx test` neither builds nor runs it. `dx build` and `bazel test` build it without running it. It takes no `size`, `timeout`, `flaky`, `local` or `shard_count`.

Go keeps the seed inputs of a `Fuzz` function next to your unit tests, so `go_fuzz_test` runs neither the seeds nor the `Test` functions in `srcs` outside `dx fuzz`. To run them with `dx test`, put the same `srcs` in a `go_test` too:

```starlark
go_test(
    name = "parse_test",
    srcs = ["parse_test.go"],
    embed = [":parse"],
)

go_fuzz_test(
    name = "parse_fuzz",
    srcs = ["parse_test.go"],
    embed = [":parse"],
)
```

If you commit seed files under `testdata/fuzz/`, add `data = glob(["testdata/**"])` to both targets.

`args` goes to `<name>`, `env` goes to `<name>_run`, and `target_compatible_with`, `deprecation` and `toolchains` go to `<name>` and `<name>_bin`. `args` and `env` can use the make variables of `toolchains`. Other attributes go to `<name>_bin`. `ocaml_fuzz_test` takes the attributes of `ocaml_binary`. Your `tags` go to all of these targets, and `<name>` also gets `dx-fuzz`. A fuzz target is always `testonly`, so `testonly = False` is an error.

`dx fuzz` runs the program with the `args` and `env` of the target, also when it replays a crash:

```starlark
cc_fuzz_test(
    name = "parser_fuzz",
    srcs = ["parser_fuzz.cc"],
    args = [
        "-dict=$(rootpath parser.dict)",
        "-max_len=4096",
    ],
    data = ["parser.dict"],
)
```

- When `args` and dx set the same flag, such as `-max_total_time`, the value from dx wins.
- A replay leaves out arguments that do not start with `-`, such as a corpus directory, for the libFuzzer and Jazzer engines.
- Go and Jazzer programs start in a temporary directory. dx makes a file path in `args` absolute, but not one in `env`.
- With `ocaml_fuzz_test`, `args` can only hold `-r <n>` or `--repeat=<n>`, the number of inputs per seed (500 by default), `-v` or `--verbose`, and `-s <n>` or `--seed=<n>`. `dx fuzz` picks its own seeds, so it ignores `-s`.

| Language   | Macro                                                           | Load from                        | Notes                                                                                                                                                                                                                                                                                                             |
| ---------- | --------------------------------------------------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Go         | `go_fuzz_test(name, srcs, embed)`                               | `@rules_dx//go:defs.bzl`         | Runs the `Fuzz` function in `srcs`. When there is more than one, set `target_function = "FuzzParse"`. The fuzzer learns from the code in `srcs` and `embed`, not from the code in `deps`.                                                                                                                         |
| C and C++  | `cc_fuzz_test(name, srcs)`                                      | `@rules_dx//cc:defs.bzl`         | A libFuzzer binary with AddressSanitizer. `srcs` define `LLVMFuzzerTestOneInput`.                                                                                                                                                                                                                                 |
| D          | `d_fuzz_test(name, srcs)`                                       | `@rules_dx//d:defs.bzl`          | Builds with LDC's `-fsanitize=fuzzer,address` and the pinned LLVM's libFuzzer. `srcs` define `LLVMFuzzerTestOneInput`, for example through `ldc.libfuzzer`.                                                                                                                                                       |
| Dart       | `dart_fuzz_test(name, srcs, deps)`                              | `@rules_dx//dart:defs.bzl`       | Runs [fuzz.dart](https://github.com/kevmoo/fuzz.dart) on the top-level `void fuzzTarget(Uint8List data)` in `main` (`<name>.dart`, else the single source). The fuzzer learns from the `lib/` code of the packages in `deps` that are in your repository. An uncaught error is a crash. Linux only.               |
| Elixir     | `elixir_fuzz_test(name, srcs, deps)`                            | `@rules_dx//elixir:defs.bzl`     | Runs [ExFuzz](https://github.com/Snehil-Shah/ex_fuzz) on `main` (`<name>.exs`, else the single source), which calls `DxFuzz.fuzz(fn data -> ... end)`. The fuzzer learns from the apps in `deps` that are in your repository. A raised error, exit or throw is a crash. `--jobs` does nothing. Linux only.        |
| Erlang     | `erlang_fuzz_test(name, srcs, deps)`                            | `@rules_dx//erlang:defs.bzl`     | Same as Elixir. The module in `main` (`<name>.erl`, else the single source) exports `fuzz_one_input/1`. It uses the Elixir toolchain.                                                                                                                                                                             |
| Fortran    | `fortran_fuzz_test(name, srcs, deps)`                           | `@rules_dx//fortran:defs.bzl`    | A libFuzzer binary. `srcs` define `LLVMFuzzerTestOneInput` with `bind(c)`. The fuzzer learns from your Fortran code. AddressSanitizer does not check Fortran array accesses. Linux and macOS.                                                                                                                     |
| Lua        | `lua_fuzz_test(name, srcs, deps)`                               | `@rules_dx//lua:defs.bzl`        | A [luzer](https://github.com/ligurio/luzer) binary. `main` (`<name>.lua`, else the single source) calls `require("luzer").Fuzz`. A Lua error is a crash. Linux and macOS.                                                                                                                                         |
| PHP        | `php_fuzz_test(name, srcs, deps)`                               | `@rules_dx//php:defs.bzl`        | Runs [PHP-Fuzzer](https://github.com/nikic/PHP-Fuzzer) on `main` (`<name>.php`, else the single source), which returns the closure to fuzz. An `Error` is a crash, an `Exception` is not. `--jobs` does nothing.                                                                                                  |
| Ruby       | `ruby_fuzz_test(name, srcs, deps)`                              | `@rules_dx//ruby:defs.bzl`       | Runs [Ruzzy](https://github.com/trailofbits/ruzzy) on `main` (`<name>.rb`, else the single source), which calls `Ruzzy.fuzz`. An uncaught exception is a crash. Only your Ruby code guides the fuzzer. `--jobs` does nothing. Linux only.                                                                         |
| Rust       | `rust_fuzz_test(name, srcs, deps = ["@crates//libfuzzer-sys"])` | `@rules_dx//rust:defs.bzl`       | A `libfuzzer-sys` binary with AddressSanitizer. The source is `#![no_main]` and calls `fuzz_target!`. `@crates` is your own crate hub. Linux, macOS and Windows x86_64. On Windows a panic writes a crash file when `libfuzzer-sys` is 0.4.9 to 0.4.13. A direct call to `std::process::abort` writes none there. |
| Python     | `python_fuzz_test(name, srcs, deps = ["@pypi//atheris"])`       | `@rules_dx//python:defs.bzl`     | A binary that calls `atheris.Setup` and `atheris.Fuzz`. Linux x86_64 only.                                                                                                                                                                                                                                        |
| JavaScript | `javascript_fuzz_test(name, srcs)`                              | `@rules_dx//javascript:defs.bzl` | Runs the `fuzz(data)` function that `main` (`<name>.js`, `.mjs` or `.cjs` in `srcs`, else the single source) exports with [Jazzer.js](https://github.com/CodeIntelligenceTesting/jazzer.js).                                                                                                                      |
| TypeScript | `typescript_fuzz_test(name, srcs)`                              | `@rules_dx//typescript:defs.bzl` | Same as JavaScript, with `.ts`, `.mts` or `.cts`.                                                                                                                                                                                                                                                                 |
| C#         | `csharp_fuzz_test(name, srcs, deps)`                            | `@rules_dx//csharp:defs.bzl`     | A harness that calls `Fuzzer.LibFuzzer.Run` from SharpFuzz. Each library in `deps` is instrumented at build time. NuGet packages are not. Linux and macOS.                                                                                                                                                        |
| F#         | `fsharp_fuzz_test(name, srcs, deps)`                            | `@rules_dx//fsharp:defs.bzl`     | Same as C# with an F# harness. Linux and macOS.                                                                                                                                                                                                                                                                   |
| OCaml      | `ocaml_fuzz_test(name, main, deps)`                             | `@rules_dx//ocaml:defs.bzl`      | Runs Crowbar with fresh seeds until the budget is up.                                                                                                                                                                                                                                                             |
| Java       | `java_fuzz_test(name, srcs, target_class)`                      | `@rules_dx//java:defs.bzl`       | A Jazzer binary. `target_class` has a static `fuzzerTestOneInput(byte[])`.                                                                                                                                                                                                                                        |
| Kotlin     | `kotlin_fuzz_test(name, srcs, target_class)`                    | `@rules_dx//kotlin:defs.bzl`     | Same as Java. The method is on an `object` and marked `@JvmStatic`.                                                                                                                                                                                                                                               |
| Scala      | `scala_fuzz_test(name, srcs, target_class)`                     | `@rules_dx//scala:defs.bzl`      | Same as Java. The method is on a top-level `object`.                                                                                                                                                                                                                                                              |
| Swift      | `swift_fuzz_test(name, srcs)`                                   | `@rules_dx//swift:defs.bzl`      | A libFuzzer binary with AddressSanitizer. The source exports `LLVMFuzzerTestOneInput` with `@_cdecl`. Linux only.                                                                                                                                                                                                 |

For Jazzer.js, list `@jazzer.js/core` in the root `package.json`, or set `node_modules` to the packages of another one. With pnpm, add `packageExtensions` that give `@jazzer.js/bug-detectors` the deps `@babel/core` and `@babel/types`, and give `@jazzer.js/instrumentor` the dep `@babel/types`. Jazzer.js runs on Linux, macOS arm64 and x64, and Windows x64.

## Write your own runner

Any target tagged `dx-fuzz` with a runner named `<name>_run` next to it works. For each target, dx runs:

```sh
bazel run //pkg:parser_run -- --time <seconds> --out .cache/dx/fuzz/pkg/parser/
```

With `--jobs <n>`, dx also passes the jobs count to the runner:

```sh
bazel run //pkg:parser_run -- --time <seconds> --out .cache/dx/fuzz/pkg/parser/ --jobs <n>
```

The runner resolves the output directory against `BUILD_WORKSPACE_DIRECTORY` and writes each crash there as `crash-<hash>`. It must also replay one crash file:

```sh
bazel run //pkg:parser_run -- --repro <file>
```

The built-in `<name>_run` runners also take `--runs <n>` in place of `--time` to stop after a fixed number of inputs, and `--seed <n>` to fix the fuzzer's random seed. Go fuzzing cannot be seeded, so the Go runner rejects `--seed`.

| Runner exit | Meaning                   |
| ----------- | ------------------------- |
| `0`         | No crash.                 |
| `77`        | A crash file was written. |
| Other       | Tool error.               |

## Output

Text prints `Fuzzing <label> for <n>s` on stderr before each target. `--quiet` hides it. A crash prints this on stderr:

```text
dx: fuzz_crash: //pkg:parser crashed
next: run `dx run //pkg:parser_run -- --repro .cache/dx/fuzz/pkg/parser/crash-<hash>` to replay the crash.
```

A runner that stops for another reason prints `dx: fuzz_failed: <runner> exited <code>` and a `next:` line. dx then goes on with the next target. Run `dx explain fuzz_crash` or `dx explain fuzz_failed` to read more. No `dx-fuzz` target in scope prints `dx: no dx-fuzz targets in scope`.

Crash files stay under `.cache/dx/fuzz/<package>/<name>/`. The inputs the fuzzer saves stay in `corpus/` in that directory, and the next run of the target starts from them. OCaml targets keep no corpus. The `.gitignore` that `dx init` writes ignores `/.cache/dx/`.

With `--output json`, dx writes `command_started`, one `error` per crash or runner failure, and `command_finished`. The code is `fuzz_crash` or `fuzz_failed`, and `next` says what to do. A `fuzz_crash` error also has `target`, `runner`, `crash_path`, and `repro`, the command that replays the crash as a list of words.

Reports: none.

## Exit codes

| Code              | Meaning                                                       |
| ----------------- | ------------------------------------------------------------- |
| `0`               | No target crashed, or no target in scope is tagged `dx-fuzz`. |
| `1`               | A target crashed.                                             |
| `2`               | Usage or scope error, such as a bad `--budget`.               |
| `36`              | dx could not create its temporary or profile directory.       |
| The runner's code | The runner exited nonzero without a crash, or Bazel failed.   |
| `128`+N           | Signal N stopped a runner or dx.                              |

dx runs every target and exits with the code of the first one that failed.
