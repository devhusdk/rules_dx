# C and C++

Build, run and test C and C++ code with rules_dx. The
[C and C++ page](https://devhusdk.github.io/rules_dx/docs/languages/cc.html)
lists setup, every rule and the tools dx runs.

## Headers under `include/`

```text
include/geometry/shape.h
src/shape.cpp
tests/shape_test.cpp
```

`dx generate` makes `#include "geometry/shape.h"` work, and a program that
includes a header also gets the library with its source. If you hit
`undefined symbol`, add that library yourself, with `# keep` so generate leaves
it:

```starlark
deps = [
    "//include/geometry",
    "//src/geometry",  # keep
],
```

`dx check` reads a `.h` file as C unless its library is C++. Generate tags
header-only libraries with a namespace, class or template `c++`; add the tag to
any other C++ header.

## Dependencies

### Packages

Find a library in the [Bazel Central Registry](https://registry.bazel.build),
then:

```sh
dx add --apply bazel:cli11 2.7.2
```

Include its header and run `dx generate --apply`; the target lands in `deps`. A
test without a `main` also gets `gtest_main` or `catch2_main`. If a command says
`Direct dependency check failed`, write the version the error names.

To pick another target of a module, or one dx doesn't know, name it once. It
applies to that folder and below:

```starlark
# gazelle:resolve cc gtest/gtest.h @googletest//:gtest
```

#### Header-only libraries

For one the registry doesn't have, download it in `MODULE.bazel`:

```starlark
http_archive = use_repo_rule("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")

http_archive(
    name = "lefticus_tools",
    build_file = "//third_party:lefticus_tools.BUILD.bazel",
    sha256 = "f3dbbe988a1211f6a4135c8279b00eb1976ab111eac1d2ecd6a29a5aba6f7cf7",
    strip_prefix = "tools-8f3702fb70bfee80ef28e48472dc62bdb4713b1f",
    urls = ["https://github.com/lefticus/tools/archive/8f3702fb70bfee80ef28e48472dc62bdb4713b1f.tar.gz"],
)
```

In `third_party/lefticus_tools.BUILD.bazel` (the folder needs a `BUILD.bazel`
too):

```starlark
load("@rules_dx//cc:defs.bzl", "cc_library")

cc_library(
    name = "tools",
    hdrs = glob(["include/**/*.hpp"]),
    includes = ["include"],
    visibility = ["//visibility:public"],
)
```

Then tell dx which includes it provides, in the root `BUILD.bazel`:

```starlark
# gazelle:resolve_regexp cc ^lefticus/tools/ @lefticus_tools//:tools
```

Coming from Conan or vcpkg? `dx init --apply` adds your packages; see
[Conan and vcpkg packages](../docs/cli/commands/init.md#conan-and-vcpkg-packages).

### CMake and Make projects

`cmake_library` builds a project from its own CMake files. rules_dx brings CMake
and Ninja. Download it with `http_archive` as above, expose its files as a
`filegroup` named `all_srcs`, then:

```starlark
load("@rules_dx//cmake:defs.bzl", "cmake_library")

cmake_library(
    name = "zlib",
    cache_entries = {
        "ZLIB_BUILD_SHARED": "OFF",
        "ZLIB_BUILD_TESTING": "OFF",
    },
    lib_source = "@zlib//:all_srcs",
    out_static_libs = select({
        "@platforms//os:windows": ["libzs.lib"],
        "//conditions:default": ["libz.a"],
    }),
    visibility = ["//visibility:public"],
)
```

Use it in `deps` like any library.

| Attribute                            | What you put in it                         |
| ------------------------------------ | ------------------------------------------ |
| `lib_source`                         | The filegroup of the project's files.      |
| `cache_entries`                      | CMake `-D` options.                        |
| `out_static_libs`, `out_shared_libs` | Library file names installed into `lib`.   |
| `out_interface_libs`                 | On Windows, the `.lib` of a `.dll`.        |
| `out_headers_only`                   | `True` for header-only libraries.          |
| `deps`                               | Libraries the project needs.               |
| `srcs`                               | Your own CMake files, for format and lint. |

`make_library` from `@rules_dx//make:defs.bzl` does the same for a Makefile,
running `make` and `make install PREFIX=<dir>`:

```starlark
load("@rules_dx//make:defs.bzl", "make_library")

make_library(
    name = "greet",
    lib_source = "@greet//:all_srcs",
    out_static_libs = ["libgreet.a"],
)
```

`cmake_library` runs on Linux, macOS and Windows, and can cross-build from
Linux x86_64 to arm64. `make_library` runs on Linux and macOS. Both need `bash`
(Git for Windows has it) and have no network, so projects that use
`FetchContent` or CPM need those dependencies as modules.

### Move your own CMake project

`dx init --apply` writes targets for your sources. The rest you move by hand:

| In CMake                            | With dx                                                        |
| ----------------------------------- | -------------------------------------------------------------- |
| `find_package`, `FetchContent`, CPM | [A module](#packages), or [an archive](#header-only-libraries) |
| `CMAKE_CXX_STANDARD 23`             | `build --cxxopt=-std=c++23` in `.bazelrc`                      |
| `target_compile_definitions`        | `defines`, or `local_defines`                                  |
| `configure_file`                    | [`expand_template`](#files-from-configure_file)                |
| `add_test`, `catch_discover_tests`  | [A test file](#tests) named `<name>_test.cpp`                  |

#### Files from `configure_file`

```starlark
load("@bazel_skylib//rules:expand_template.bzl", "expand_template")
load("@rules_dx//cc:defs.bzl", "cc_library")

expand_template(
    name = "config_header",
    out = "myproject/config.hpp",
    substitutions = {
        "@PROJECT_NAME@": "myproject",
        "@PROJECT_VERSION@": "1.2.0",
    },
    template = "config.hpp.in",
)

cc_library(
    name = "config",
    hdrs = ["myproject/config.hpp"],
    includes = ["."],
    visibility = ["//visibility:public"],
)
```

`dx generate --apply` adds `bazel_skylib` and wires `:config` into targets that
include the header.

## Protobuf and gRPC

With `bazel_dep(name = "rules_cc")`, `dx generate` writes a `cc_proto_library`
for each `protobuf_library`; with `bazel_dep(name = "grpc")` also a
`cc_grpc_library` for services:

```starlark
load("@rules_dx//cc:grpc.bzl", "cc_grpc_library")
load("@rules_dx//cc:proto.bzl", "cc_proto_library")
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "greeter_proto",
    srcs = ["greeter.proto"],
)

cc_proto_library(
    name = "greeter_cc_proto",
    proto = ":greeter_proto",
)

cc_grpc_library(
    name = "greeter_cc_grpc",
    cc_proto = ":greeter_cc_proto",
    proto = ":greeter_proto",
)
```

Include `greeter.grpc.pb.h` by the path the `.proto` is imported by.

## Quality

```sh
dx lint //hello:hello
```

`clang_format` formats, `clang_tidy` and `typos` lint, `clang_syntax`
typechecks. On Objective-C the last two clang tools run on macOS only. A root
`.clang-tidy` replaces the shipped checks; start with
`dx config override clang_tidy` (see
[configs you copy](../docs/cli/commands/config.md#configs-you-copy)).

`clang_tidy` reports findings in a target's sources and in the headers it
lists in `hdrs`, `srcs` or `textual_hdrs`.

Turn a check off with the tag `no-format`, `no-lint` or `no-typecheck`. Targets
declare `<name>.format`, `<name>.lint` and `<name>.typecheck` (`<name>_bin.*`
for `cc_fuzz_test` and `cc_bench`), so don't reuse those names.

### Warnings

Warnings fail the build: `-Wall -Wextra -Werror` with GCC and Clang, `/W4 /WX`
with MSVC and clang-cl, plus a strict set such as `-Wpedantic`, `-Wshadow` and
`-Wconversion`. Headers from other modules don't count.

Turn off one warning on a target with `cxxopts` for C++ or `conlyopts` for C. GCC
rejects a flag of the other language, so `copts` fits only a flag both accept:

```python
cc_library(
    name = "legacy",
    srcs = ["legacy.cc"],
    cxxopts = ["-Wno-old-style-cast"],
)
```

Your flags come after the defaults, so they win. The others still fail the build.
To let all warnings of a target pass, set `copts = ["-Wno-error"]`, or `["/WX-"]`
for MSVC. An Objective-C target, or any target on the Apple toolchain, also needs
`features = ["-treat_warnings_as_errors"]`.

### Warnings in headers

The `copts` of a library don't reach the targets that include its headers. To
stop a header from failing them, pick one of two ways.

**Vendored headers.** Set `includes` (or `strip_include_prefix`) and the
`system_include_paths` feature on the library:

```python
cc_library(
    name = "legacy",
    hdrs = ["include/legacy/legacy.h"],
    features = ["system_include_paths"],
    includes = ["include"],
)
```

Include it by its short path, with angle brackets. The targets that include it
set nothing:

```cpp
#include <legacy/legacy.h>
```

- This hides the warnings in those headers from the targets that include them. GCC
  still reports a few, such as `array-bounds`, in optimized builds.
- `dx lint` and `dx typecheck` still check the headers on the library itself. Its
  `copts` relax compiler warnings there; `clang_tidy` checks take
  [their own config](../docs/cli/commands/config.md#config-in-a-subfolder).
- An include by full path, such as `"third_party/legacy/include/legacy/legacy.h"`,
  still fails.
- The feature covers the whole include folder. A target that also uses another
  library with headers there gets no warnings from those either, so give relaxed
  headers a folder of their own. With `includes = ["."]` in the root
  package, GCC and clang-cl hide the warnings of every header in the repository.

**One warning, or a header included by full path.** Turn the warning off in the
header. Give a reason after it, or `dx lint` fails:

```cpp
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wfloat-equal" // only exact 0 divides by zero
inline double inverse(double value) { return value == 0 ? 0 : 1 / value; }
#pragma GCC diagnostic pop
```

GCC, Clang and clang-cl read these lines. For MSVC, use `#pragma warning` behind
`#if defined(_MSC_VER) && !defined(__clang__)`, and the lines above in the `#else`.

GCC and Clang fail on a warning name they don't know. Put a name only Clang knows
behind `#ifdef __clang__`, and one only GCC knows behind `#ifndef __clang__`.

A macro is checked where it is used, so a pragma around its definition does not
help.

## Shared libraries

`cc_shared_library` links your libraries into one `.so`, `.dylib` or `.dll`:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary", "cc_library", "cc_shared_library")

cc_library(
    name = "greet",
    srcs = ["greet.cc"],
    hdrs = ["greet.h"],
)

cc_shared_library(
    name = "greet_shared",
    deps = [":greet"],
)

cc_binary(
    name = "app",
    srcs = ["app.cc"],
    dynamic_deps = [":greet_shared"],
    deps = [":greet"],
)
```

List the library in `deps` for headers and the shared one in `dynamic_deps`. You
get `libgreet_shared.so`, `.dylib` or `greet_shared.dll`; `shared_lib_name`
changes it.

## Tests

`dx generate` writes a `cc_test` for `<name>_test.cpp`. It also does for
`test_<name>.cpp`, `test.cpp`, `tests.cpp`, `<name>_tests.cpp`, `<name>-test.cpp`,
`<name>-tests.cpp`, `<name>Test.cpp` and `<name>Tests.cpp` when they have a `main` or include GoogleTest, Catch2 or
doctest.

A GoogleTest binary with no test case fails. A program without GoogleTest passes
when it returns 0.

## Coverage

`dx coverage` and `bazel coverage` work for `cc_test` with LLVM and GCC (GCC on
Linux x86_64 only). With MSVC, tests run without coverage.

## Debug symbols

Ship a small binary and keep the symbols for crash reports:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "app",
    srcs = ["app.cc"],
    copts = ["-g"],
    features = ["-strip_debug_symbols"],
)
```

Build the symbols:

```sh
bazel build //pkg:app.debug_symbols
```

| Platform | Binary          | Debug symbols | Manifest           |
| -------- | --------------- | ------------- | ------------------ |
| Linux    | `app`, stripped | `app.debug`   | `app.symbols.json` |
| macOS    | `app`           | `app.dSYM`    | `app.dsym.json`    |
| Windows  | `app.exe`       | `app.pdb`     | `app.pdb.json`     |

`--output_groups=binary` or `symbols` builds one part. The build fails without
`-g`. A `//...` build skips these targets; the tag `no-debug_symbols` removes
one. Look up an address:

```sh
llvm-symbolizer --obj=app.debug 0x401136
llvm-symbolizer --obj=app.dSYM/Contents/Resources/DWARF/app 0x100003f40
llvm-symbolizer --obj=app.exe --pdb=app.pdb --relative-address 0x1000
```

## Bench and fuzz

`cc_bench` builds a Google Benchmark binary for `dx bench`. `dx generate`
writes one for a source that includes `<benchmark/benchmark.h>` and has
`BENCHMARK_MAIN()` or `main`:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_bench")

cc_bench(
    name = "parse_bench",
    srcs = ["parse_bench.cc"],
)
```

Google Benchmark comes with rules_dx. `<name>` is the test `dx bench` runs and
`<name>_bin` the binary; it writes `dx-bench.json`. A benchmark that calls
`SkipWithError` fails the test, which prints its name and message.
`SkipWithMessage` leaves it out and the test passes.

`dx generate` writes a `cc_fuzz_test` for each source that defines
`LLVMFuzzerTestOneInput`. A `main` that only runs a harness without libFuzzer
is in no target.

## API docs

`dx docs` documents the public `hdrs` of each `cc_library` and
`cc_objc_library` with Doxygen. For one library, run
`bazel build //path:lib.docs`; `docs_package` sets its package name. See the
[support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html)
for hosts without C++ docs.

## Toolchain

LLVM is the default. To bring your own, see
[Use your own C/C++ toolchain](../docs/own-cc-toolchain.md).

### Options

`copts`, `defines`, `features`, `includes` and `linkopts` reach the compiler as
you write them, `select()` included, and the language standard is never
rewritten.

### Builds without a sandbox

On Linux and macOS, LLVM and Xcode compiles need a sandbox. See
[Builds without a sandbox](../docs/bazel-for-dx-users.md#builds-without-a-sandbox).

### GCC

```text
common --@rules_dx//cc:compiler=gcc
```

GCC builds for Linux x86_64 and arm64 (glibc 2.28), from those hosts. Other
targets fail; there is no fallback to LLVM. libstdc++ and libgcc link
statically, so don't pass `std::` types across a `.so` boundary. To ship them
instead, use `--features=dynamic_libstdcxx` with dynamically linked targets.

### Sanitizers

```sh
bazel test --@rules_dx//cc:compiler=gcc --features=asan //pkg:test
bazel test --@rules_dx//cc:compiler=gcc --features=ubsan //pkg:test
```

With `bazel run` on a `cc_binary`, also set
`ASAN_OPTIONS=verify_asan_link_order=0`. On macOS, `asan`, `ubsan` and `tsan`
use Xcode.

### MSVC

```text
common --@rules_dx//cc:compiler=msvc
```

MSVC builds on Windows x86_64 or arm64 for those targets, with no fallback to
clang-cl. Accept the license in your root `MODULE.bazel`:

```starlark
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["visual-studio-build-tools"])
```

### macOS

macOS builds use Xcode on a Mac, and `@llvm` with a pinned SDK elsewhere. The
minimum version is 14.0:

```text
common --macos_minimum_os=15.0
common --host_macos_minimum_os=15.0
```

### Objective-C

`cc_objc_library` is upstream `objc_library`, including rules_apple resources
and `module_name`.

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

`tool_test` runs under Wasmtime and sees only the declared `args`, `env`,
`env_inherit` and `data`. Read data at `/$(rlocationpath)`. A test is for WASI or
for native platforms, not both, and has no coverage.

C++ has no standard library here yet (`'string' file not found`), and
`web_wasm32` has no C library either. Only LLVM builds WebAssembly.
