# `dx fuzz`

Use `dx fuzz` to run your fuzz targets for a set time and keep every crash they find. A fuzz target feeds random input to your code.

```sh
dx fuzz //pkg:parser
dx fuzz --budget 5m //pkg/...
dx fuzz --budget 90s --jobs 4
dx run //pkg:parser_run -- --repro .cache/dx/fuzz/pkg/parser/crash-<hash>
```

The last line replays a crash dx found.

## Usage

```text
dx fuzz [--output json] [--offline] [--here] [--budget <duration>] [--jobs <n>] [scope ...]
```

## Flags

| Flag                                                                                   | What it does                                                       |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `--budget <duration>`                                                                  | Time per target, such as `90`, `90s`, `5m` or `1h`. Default `60s`. |
| `--jobs <n>`                                                                           | Jobs each fuzz runner may use.                                     |
| `--offline`                                                                            | Downloads nothing. Uses only what [`dx fetch`](fetch.md) fetched.  |
| `--here`                                                                               | Runs on the current directory tree.                                |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                             |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                            |

There is no `--platform`, `--debug` or `--release`: fuzzers run on your machine with the compiler options they need.

## Scopes

Pass labels, patterns, files or directories. With no scope, `dx fuzz` runs `//...`. Only targets tagged `dx-fuzz` run, one after another. A `manual` one runs only when you name its label. Folders with [`# dx:exclude`](config.md#leave-out-a-folder) are skipped.

## Declare a fuzz target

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

Every `<lang>_fuzz_test` macro makes `<name>` (the `dx-fuzz` target), `<name>_run` (the runner dx calls) and usually `<name>_bin`. `args` apply when fuzzing and replaying; flags dx sets, such as `-max_total_time`, win. `env` goes to the runner. Fuzz targets are always `testonly`.

A fuzz target is not a test, so only `dx fuzz` runs it. `dx test` neither builds nor runs it, while `dx build` and `bazel test` only build it. It takes no `size`, `timeout`, `flaky`, `local` or `shard_count`.

So `go_fuzz_test` does not run the seed inputs or `Test` functions of its `srcs` under `dx test`. To run them, put the same `srcs` in a `go_test` too:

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

A few things about `args`:

- A replay with libFuzzer or Jazzer drops arguments that don't start with `-`, such as a corpus directory.
- Go and Jazzer programs start in a temporary directory. dx makes file paths in `args` absolute, not ones in `env`.
- `ocaml_fuzz_test` takes only `-r <n>`/`--repeat=<n>` (inputs per seed, default 500), `-v`/`--verbose` and `-s <n>`/`--seed=<n>` (ignored by `dx fuzz`, which picks its own seeds).

| Language   | Macro                                                           | Load from                        | Notes                                                                                                                                                                               |
| ---------- | --------------------------------------------------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Go         | `go_fuzz_test(name, srcs, embed)`                               | `@rules_dx//go:defs.bzl`         | Runs the `Fuzz` function in `srcs`; with several, set `target_function`. Learns from `srcs` and `embed`, not `deps`.                                                                |
| C and C++  | `cc_fuzz_test(name, srcs)`                                      | `@rules_dx//cc:defs.bzl`         | libFuzzer. AddressSanitizer checks it on Linux and macOS, not Windows. `srcs` define `LLVMFuzzerTestOneInput`.                                                                                                            |
| D          | `d_fuzz_test(name, srcs)`                                       | `@rules_dx//d:defs.bzl`          | libFuzzer via LDC. `srcs` define `LLVMFuzzerTestOneInput`, for example through `ldc.libfuzzer`. `dx fuzz` fails on Windows.                                                                                     |
| Dart       | `dart_fuzz_test(name, srcs, deps)`                              | `@rules_dx//dart:defs.bzl`       | [fuzz.dart](https://github.com/kevmoo/fuzz.dart) on `void fuzzTarget(Uint8List data)` in `main`. An uncaught error is a crash. Linux only.                                          |
| Elixir     | `elixir_fuzz_test(name, srcs, deps)`                            | `@rules_dx//elixir:defs.bzl`     | [ExFuzz](https://github.com/Snehil-Shah/ex_fuzz) on `main`, which calls `DxFuzz.fuzz(fn data -> ... end)`. A raise, exit or throw is a crash. No `--jobs`. Linux only.              |
| Erlang     | `erlang_fuzz_test(name, srcs, deps)`                            | `@rules_dx//erlang:defs.bzl`     | Like Elixir; the module in `main` exports `fuzz_one_input/1`.                                                                                                                       |
| Fortran    | `fortran_fuzz_test(name, srcs, deps)`                           | `@rules_dx//fortran:defs.bzl`    | libFuzzer. `srcs` define `LLVMFuzzerTestOneInput` with `bind(c)`. No AddressSanitizer checks on Fortran arrays. Linux and macOS.                                                    |
| Lua        | `lua_fuzz_test(name, srcs, deps)`                               | `@rules_dx//lua:defs.bzl`        | [luzer](https://github.com/ligurio/luzer). `main` calls `require("luzer").Fuzz`. Linux and macOS.                                                                                   |
| PHP        | `php_fuzz_test(name, srcs, deps)`                               | `@rules_dx//php:defs.bzl`        | [PHP-Fuzzer](https://github.com/nikic/PHP-Fuzzer); `main` returns the closure. An `Error` is a crash, an `Exception` is not. No `--jobs`.                                           |
| Ruby       | `ruby_fuzz_test(name, srcs, deps)`                              | `@rules_dx//ruby:defs.bzl`       | [Ruzzy](https://github.com/trailofbits/ruzzy); `main` calls `Ruzzy.fuzz`. Only your Ruby code guides it. No `--jobs`. Linux only.                                                   |
| Rust       | `rust_fuzz_test(name, srcs, deps = ["@crates//libfuzzer-sys"])` | `@rules_dx//rust:defs.bzl`       | `#![no_main]` and `fuzz_target!`; `@crates` is your crate hub. Linux, macOS, Windows x86_64 (crash files on panic need `libfuzzer-sys` 0.4.9 to 0.4.13; `abort` writes none there). |
| Python     | `python_fuzz_test(name, srcs)`       | `@rules_dx//python:defs.bzl`     | Calls `atheris.Setup` and `atheris.Fuzz`. Learns from `main` and the modules it imports. Linux and macOS.                                                                                                                        |
| JavaScript | `javascript_fuzz_test(name, srcs)`                              | `@rules_dx//javascript:defs.bzl` | [Jazzer.js](https://github.com/CodeIntelligenceTesting/jazzer.js) on the `fuzz(data)` that `main` exports.                                                                          |
| TypeScript | `typescript_fuzz_test(name, srcs)`                              | `@rules_dx//typescript:defs.bzl` | Like JavaScript, with `.ts`, `.mts` or `.cts`.                                                                                                                                      |
| C#         | `csharp_fuzz_test(name, srcs, deps)`                            | `@rules_dx//csharp:defs.bzl`     | SharpFuzz's `Fuzzer.LibFuzzer.Run`. Libraries in `deps` are instrumented, NuGet packages are not.                                                                  |
| F#         | `fsharp_fuzz_test(name, srcs, deps)`                            | `@rules_dx//fsharp:defs.bzl`     | Like C#.                                                                                                                                                           |
| OCaml      | `ocaml_fuzz_test(name, main, deps)`                             | `@rules_dx//ocaml:defs.bzl`      | Crowbar with fresh seeds until the budget is up.                                                                                                                                    |
| Java       | `java_fuzz_test(name, srcs, target_class)`                      | `@rules_dx//java:defs.bzl`       | Jazzer. `target_class` has a static `fuzzerTestOneInput(byte[])`.                                                                                                                   |
| Kotlin     | `kotlin_fuzz_test(name, srcs, target_class)`                    | `@rules_dx//kotlin:defs.bzl`     | Like Java, on an `object` with `@JvmStatic`.                                                                                                                                        |
| Scala      | `scala_fuzz_test(name, srcs, target_class)`                     | `@rules_dx//scala:defs.bzl`      | Like Java, on a top-level `object`.                                                                                                                                                 |
| Swift      | `swift_fuzz_test(name, srcs)`                                   | `@rules_dx//swift:defs.bzl`      | libFuzzer. Export `LLVMFuzzerTestOneInput` with `@_cdecl`. Linux and macOS.                                                                                                              |

Where `main` is not set, it is picked as in [Main entry points](README.md#main-entry-points).

For Jazzer.js, add `@jazzer.js/core` to the root `package.json` (or set `node_modules` to another one's packages). With pnpm, also add `packageExtensions` giving `@jazzer.js/bug-detectors` the deps `@babel/core` and `@babel/types`, and `@jazzer.js/instrumentor` the dep `@babel/types`. Jazzer.js runs on Linux, macOS and Windows x64.

## Write your own runner

Tag any target `dx-fuzz` and put a runner named `<name>_run` next to it. dx runs:

```sh
bazel run //pkg:parser_run -- --time <seconds> --out .cache/dx/fuzz/pkg/parser/ [--jobs <n>]
bazel run //pkg:parser_run -- --repro <file>
```

The runner resolves `--out` against `BUILD_WORKSPACE_DIRECTORY` and writes each crash there as `crash-<hash>`. It exits `0` for no crash, `77` when it wrote a crash file, and anything else for a tool error. The built-in runners also take `--runs <n>` instead of `--time`, and `--seed <n>` (not Go).

## Output

A crash looks like this:

```text
dx: fuzz_crash: //pkg:parser crashed
next: run `dx run //pkg:parser_run -- --repro .cache/dx/fuzz/pkg/parser/crash-<hash>` to replay the crash.
```

A runner that fails for another reason prints `dx: fuzz_failed: <runner> exited <code>`, and dx goes on with the next target.

Ctrl-C makes dx exit `130`, start no further target and record no crash. An OCaml program killed with SIGKILL (often out of memory) isn't a crash.

Crash files and the saved `corpus/` stay under `.cache/dx/fuzz/<package>/<name>/`, and the next run starts from that corpus (OCaml keeps none).

With `--output json` you get one `error` per crash or runner failure, with `code` (`fuzz_crash` or `fuzz_failed`) and `next`. A crash also has `target`, `runner`, `crash_path` and `repro`. There are no reports.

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
