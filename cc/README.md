# C and C++

This directory helps you build, run and test C and C++ code with rules_dx.
The [C and C++ page](https://devhusdk.github.io/rules_dx/docs/languages/cc.html) shows setup, every rule and the tools dx runs.

## Dependencies

### CMake dependencies

`cmake_library` from `@rules_dx//cmake:defs.bzl` only formats and lints CMake
files. It never builds them.

To build a CMake project, use the `cmake` rule from rules_foreign_cc. Add
`rules_foreign_cc` as a `bazel_dep` and pin cmake and ninja in your
`MODULE.bazel`. `tools.explicit()` turns off the fallback to a cmake
installed on the host:

```starlark
tools = use_extension("@rules_foreign_cc//foreign_cc:extensions.bzl", "tools")
tools.explicit()
tools.cmake(mode = "binary", version = "4.0.7")
tools.ninja(mode = "binary", version = "1.13.2")
```

Then build the project and link it like any other library. `lib_source` is a
filegroup with the project's sources:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")
load("@rules_foreign_cc//foreign_cc:defs.bzl", "cmake")

cmake(
    name = "zlib_static",
    generate_args = ["-GNinja"],
    lib_source = "@zlib//:all_srcs",
    out_static_libs = ["libz.a"],
)

cc_binary(
    name = "app",
    srcs = ["main.c"],
    deps = [":zlib_static"],
)
```

This works on Linux x86_64 with LLVM or GCC, from Linux x86_64 to Linux arm64
with LLVM, and on Windows x64 with MSVC through the Ninja generator. On Linux
the host needs only `bash`.

## Quality

### Run one check

To run one check of one target, name both:

```sh
dx lint //hello:hello
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each C and C++ target also declares its checks as targets: `<name>.format`, `<name>.lint`
and `<name>.typecheck`. For `cc_fuzz_test` and `cc_bench`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

### Warnings

Warnings fail the build by default. On one target, set
`warnings_as_errors = False` to allow warnings, or `True` to always fail on
them. To allow warnings in the whole repository, add this line to `.bazelrc`,
the file of Bazel flags at the root of your repository:

```text
common --@rules_dx//config:warnings_as_errors=false
```

GCC and Clang get `-Wall -Wextra -Werror`. MSVC and clang-cl get `/W4 /WX`.
With warnings allowed, the same warnings still print. C sources never get a
C++-only flag.

The preset in `.dx/bazelrc` sets `--features=external_include_paths`, so
headers from other Bazel modules are system headers and their warnings never
fail your targets.

These warnings come on top. GCC, MinGW GCC and Clang get
`-Wpedantic -Wshadow -Wconversion -Wsign-conversion -Wcast-align -Wcast-qual
-Wdouble-promotion -Wfloat-equal -Wformat=2 -Wimplicit-fallthrough
-Wmissing-declarations -Wpointer-arith -Wredundant-decls -Wundef -Wvla
-Wwrite-strings`. Clang also gets `-Wcomma -Wconditional-uninitialized
-Wextra-semi -Wmissing-variable-declarations -Wnewline-eof -Wnull-dereference
-Wthread-safety -Wunreachable-code -Wunused-exception-parameter`. GCC and MinGW
GCC also get `-Wduplicated-branches -Wduplicated-cond -Wlogical-op
-Wnull-dereference`. C++ sources get `-Wnon-virtual-dtor -Wold-style-cast
-Woverloaded-virtual -Wsuggest-override -Wzero-as-null-pointer-constant`, and
GCC C++ sources also get `-Wextra-semi -Wuseless-cast`. C sources get
`-Wbad-function-cast -Wmissing-prototypes -Wnested-externs
-Wold-style-definition -Wstrict-prototypes`. clang-cl gets the Clang warnings of
each language through `/clang:`. MSVC gets `/permissive-`, `/Wall` and
`/external:W0`, `/external:anglebrackets` and `/external:env:INCLUDE`, with `/wd4514`, `/wd4668`, `/wd4710`, `/wd4711`, `/wd4820` and
`/wd5045` switched off.

## Tests

A `cc_test` that links GoogleTest and has no test case fails. A filter that
matches nothing, or a disabled test, does not. A program without GoogleTest
passes when it returns 0.

## Coverage

`bazel coverage` and `dx coverage` work for `cc_test` with LLVM and with GCC.
GCC coverage runs on Linux x86_64 with the gcov that ships with the toolchain.
It fails when gcov reports a version, stamp or profile mismatch, corrupt data
or a missing notes file. MSVC builds get no coverage.

## Bench and fuzz

`cc_bench` builds a Google Benchmark binary for `dx bench`:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_bench")

cc_bench(
    name = "parse_bench",
    srcs = ["parse_bench.cc"],
)
```

It links `benchmark_main` from the `google_benchmark` module, which rules_dx
brings, so you add no `bazel_dep`. `<name>` is the test that `dx bench` runs
and `<name>_bin` is the binary. `size`, `timeout`, `args`, `data`, `env`,
`flaky`, `shard_count`, `local`, `target_compatible_with` and `visibility` go
to the test. `tags` goes to both. The other attributes go to the binary. The
test writes `dx-bench.json` with one row per benchmark, in real time and in the
unit the benchmark reports.

## API docs

`dx docs` documents the public `hdrs` of each `cc_library` with the pinned
Doxygen. You need no setup. To set the package name, declare a shard:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_doc_shard")

cc_doc_shard(
    name = "docs",
    lib = ":lib",
    package = "mylib",
)
```

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html)
lists the hosts that get no C or C++ API docs, and why.

## Toolchain

LLVM is the default compiler. To use your own compiler instead, see
[Use your own C/C++ toolchain](../docs/own-cc-toolchain.md).

### Options

`copts`, `defines`, `features`, `includes` and `linkopts` reach the compiler
exactly as you write them, `select()` values included. The language standard
is never rewritten: `-std=c++23` compiles as C++23.

### Builds without a sandbox

A compile with LLVM or Xcode fails without a sandbox, also with `clang-cl` on
Windows. See
[Builds without a sandbox](../docs/bazel-for-dx-users.md#builds-without-a-sandbox).

### GCC

To build with GCC, add this line to `.bazelrc`:

```text
common --@rules_dx//cc:compiler=gcc
```

Or pass the flag to one build:

```sh
bazel build --@rules_dx//cc:compiler=gcc //pkg/...
```

GCC 16.2.0 builds for Linux x86_64 and Linux arm64, with a glibc 2.28 floor.
Any other target fails at analysis, the step where Bazel reads BUILD files
before it runs anything. It never falls back to LLVM.

The flag covers the whole build. Tools that Bazel builds to run during the
build, such as Rust build scripts, also use GCC, so the build host must be
Linux x86_64 or Linux arm64 too.

libstdc++ and libgcc link statically, so each shared library carries its own
copy. Do not pass `std::` types across a `.so` boundary. To link them
dynamically instead, turn on the `dynamic_libstdcxx` feature:

```sh
bazel test --@rules_dx//cc:compiler=gcc --features=dynamic_libstdcxx //pkg:test
```

The feature ships the toolchain's `libstdc++.so.6` and `libgcc_s.so.1` in
runfiles, the files Bazel places next to a binary when it runs, and sets an
`$ORIGIN` rpath, so nothing loads from the host. It covers dynamically linked
targets, such as `cc_test` or a target with `linkstatic = False`. A statically
linked `cc_binary` keeps the static runtime.

### Sanitizers

With GCC, turn on AddressSanitizer or UndefinedBehaviorSanitizer with the
`asan` or `ubsan` feature:

```sh
bazel test --@rules_dx//cc:compiler=gcc --features=asan //pkg:test
bazel test --@rules_dx//cc:compiler=gcc --features=ubsan //pkg:test
```

GCC links the runtimes statically, so nothing loads from the host.
`cc_test` sets `ASAN_OPTIONS=verify_asan_link_order=0` unless the target's
`env` sets `ASAN_OPTIONS`. For a `cc_binary` you start with `bazel run`, set
it yourself:

```sh
ASAN_OPTIONS=verify_asan_link_order=0 bazel run --@rules_dx//cc:compiler=gcc --features=asan //pkg:app
```

On a macOS host, `asan`, `ubsan` and `tsan` use the Xcode toolchain, and the
runtimes load from the installed Xcode.

### MSVC

To build with MSVC, add this line to `.bazelrc`:

```text
common --@rules_dx//cc:compiler=msvc
```

MSVC builds on a Windows x86_64 or arm64 host for Windows x86_64 or arm64.
Accept the Visual Studio Build Tools license in your root `MODULE.bazel`:

```starlark
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["visual-studio-build-tools"])
```

Only the root module's `dx_licenses.accept` tags count. A tag in a dependency's
`MODULE.bazel` is ignored.

Any other host or target fails with a message that names the supported pair.
It never falls back to clang-cl.
Tools that Bazel builds to run during the build also use MSVC.

### macOS

On a macOS host, Apple targets, `macos_*` included, build with the Xcode
toolchain. On Linux and Windows hosts, macOS targets build with `@llvm` and
the pinned `@macos_sdk`.

The minimum macOS version is 14.0 for target and host builds. To change it,
set both flags in `.bazelrc`:

```text
common --macos_minimum_os=15.0
common --host_macos_minimum_os=15.0
```

### Objective-C

`cc_objc_library` is the upstream `objc_library` under a rules_dx name.
rules_apple resources and frameworks, and the rules_swift `module_name`,
work exactly as upstream. dx sorts `srcs`, `non_arc_srcs` and `hdrs` into
quality checks by their file paths.

## Platforms

### WebAssembly

To build C for WASI, set `platforms`:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary", "cc_test")

cc_binary(
    name = "tool",
    srcs = ["main.c"],
    platforms = ["wasip1_wasm32"],
)

cc_test(
    name = "tool_test",
    srcs = ["tool_test.c"],
    args = ["/$(rlocationpath input.txt)"],
    data = ["input.txt"],
    platforms = ["wasip1_wasm32"],
)
```

`tool` is a WebAssembly module that links wasi-libc. `tool_test` runs under the
pinned Wasmtime. It sees only the `args`, `env` entries, `env_inherit` variables
and `data` files you declare. Read a data file at `/` plus its
`$(rlocationpath)`.

A test is for WASI or for other platforms, not both: write one `cc_test` for
each. It measures no coverage.

C++ has no standard library for WebAssembly yet, so `#include <string>` fails
with `'string' file not found`. C++ code that needs no standard header builds.
`web_wasm32` has no C library either, so only freestanding code builds for it,
and no `cc_test` runs there.

LLVM is the only compiler for WebAssembly. With
`--@rules_dx//cc:compiler=gcc` the build fails.
