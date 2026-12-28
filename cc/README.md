# C and C++

This directory helps you build, run and test C and C++ code with rules_dx.
The [C and C++ page](https://devhusdk.github.io/rules_dx/docs/languages/cc.html) shows setup, every rule and the tools dx runs.

## Headers under `include/`

You can keep headers in `include/` and sources in `src/`:

```text
include/geometry/shape.h
src/shape.cpp
tests/shape_test.cpp
```

`dx generate` sets `strip_include_prefix` on the library under `include/`, so
`#include "geometry/shape.h"` works. A test or binary that includes a header also
depends on the library that has its source. That is the library with a source
file of the same name, such as `shape.cpp`, or else with a source in a folder of
the same name, such as `src/geometry/area.cpp`, that includes the header. It
also gets the libraries that those sources need.

If a program or test does not link and reports `undefined symbol`, a target uses
a header without the library that has its source. Add that library to the `deps`
of the target. `# keep` stops `dx generate` from removing the line:

```starlark
deps = [
    "//include/geometry",
    "//src/geometry",  # keep
],
```

dx finds a header of your own by the path in the include, with quotes or with
angle brackets.

`dx check` reads a `.h` file as C unless its library is C++. `dx generate` adds
the tag `c++` to a library without sources whose header declares a namespace,
class or template. Add the tag yourself for any other C++ header:

```starlark
tags = ["c++"],
```

## Dependencies

### Packages

Look for a library in the [Bazel Central Registry](https://registry.bazel.build),
Bazel's public index of ready-made modules. Add it to `MODULE.bazel`:

```sh
dx add --apply bazel:cli11 2.7.2
```

If a command then stops with `Direct dependency check failed`, rules_dx needs a
newer version of that module. Write the version that the error names in
`MODULE.bazel`.

Include its header and run `dx generate --apply`. dx finds the target that has the header
and adds it to `deps`:

```starlark
cc_binary(
    name = "app",
    srcs = ["main.cpp"],
    deps = ["@cli11"],
)
```

A test file without a `main` also gets `@googletest//:gtest_main` or
`@catch2//:catch2_main`. If a header of your own has the same path, yours is used.

If dx does not know a header, or you want another target of the module, name the
target once in a `BUILD.bazel` file. The line works for that folder and the
folders below it:

```starlark
# gazelle:resolve cc gtest/gtest.h @googletest//:gtest
```

The page of the module in the registry links to its targets.

#### Header-only libraries

For a library of only headers that the registry does not have, download its
source in `MODULE.bazel`:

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

List its headers in `third_party/lefticus_tools.BUILD.bazel`. The folder also
needs a `BUILD.bazel` file, which can be empty:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_library")

cc_library(
    name = "tools",
    hdrs = glob(["include/**/*.hpp"]),
    includes = ["include"],
    visibility = ["//visibility:public"],
)
```

Tell dx which includes it provides, in the `BUILD.bazel` file at the root of
your repository, then run `dx generate --apply`:

```starlark
# gazelle:resolve_regexp cc ^lefticus/tools/ @lefticus_tools//:tools
```

If you come from Conan or vcpkg, `dx init --apply` adds your packages to
`MODULE.bazel`, see
[Conan and vcpkg packages](../docs/cli/commands/init.md#conan-and-vcpkg-packages).

### CMake and Make projects

If the registry does not have a library, let `cmake_library` build it from its
own CMake files. You don't install or pin CMake or Ninja, rules_dx brings both.

Download the source in `MODULE.bazel`:

```starlark
http_archive = use_repo_rule("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")

http_archive(
    name = "zlib",
    build_file = "//third_party:zlib.BUILD.bazel",
    sha256 = "02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584",
    strip_prefix = "zlib-1.4",
    urls = ["https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.gz"],
)
```

Give its files a name in `third_party/zlib.BUILD.bazel`:

```starlark
filegroup(
    name = "all_srcs",
    srcs = glob(["**"]),
    visibility = ["//visibility:public"],
)
```

Then build the project in `third_party/BUILD.bazel`:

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

Use it like any other library:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "app",
    srcs = ["main.c"],
    deps = ["//third_party:zlib"],
)
```

These attributes cover most projects:

| Attribute                            | What you put in it                                                  |
| ------------------------------------ | ------------------------------------------------------------------- |
| `lib_source`                         | The filegroup of the project's files.                               |
| `cache_entries`                      | The project's options, as you pass them to CMake with `-D`.         |
| `out_static_libs`, `out_shared_libs` | The names of the library files that the install step puts in `lib`. |
| `out_interface_libs`                 | On Windows, the `.lib` file that belongs to a `.dll`.               |
| `out_headers_only`                   | `True` for a library that is only headers.                          |
| `deps`                               | Other libraries the project needs.                                  |
| `srcs`                               | Your own CMake files that `dx format` and `dx lint` check.          |

If the build fails, Bazel prints the end of the CMake log and the path of the
whole log. If it says an output was not created, the library file has another
name than the one you gave.

`make_library` from `@rules_dx//make:defs.bzl` does the same for a project with
a Makefile. It runs `make`, then `make install PREFIX=<output directory>`:

```starlark
load("@rules_dx//make:defs.bzl", "make_library")

make_library(
    name = "greet",
    lib_source = "@greet//:all_srcs",
    out_static_libs = ["libgreet.a"],
)
```

`cmake_library` works on Linux, macOS and Windows, and from Linux x86_64 to
Linux arm64. `make_library` works on Linux and macOS. Both need `bash`, which
Git for Windows includes.

`cmake_library` has no network. A project that downloads its own dependencies,
with `FetchContent` or CPM, fails in it. Add those dependencies as modules and
let dx build the sources.

### Move your own CMake project

`dx init --apply` writes the targets of your sources. Move the rest of your
CMake files by hand:

| In CMake                            | With dx                                                        |
| ----------------------------------- | -------------------------------------------------------------- |
| `find_package`, `FetchContent`, CPM | [A module](#packages), or [an archive](#header-only-libraries) |
| `CMAKE_CXX_STANDARD 23`             | `build --cxxopt=-std=c++23` in `.bazelrc`                      |
| `target_compile_definitions`        | `defines`, or `local_defines` for one target only              |
| `configure_file`                    | [`expand_template`](#files-from-configure_file)                |
| `add_test`, `catch_discover_tests`  | [A test file](#tests) with the name `<name>_test.cpp`          |

#### Files from `configure_file`

`expand_template` fills in a template. You list each value. Put this in the
`BUILD.bazel` file beside `config.hpp.in`:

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

Run `dx generate --apply`. It adds `bazel_skylib` to `MODULE.bazel`, and
`:config` to the targets that include `<myproject/config.hpp>`.

## Protobuf and gRPC

`dx generate` writes a `cc_proto_library` for each `protobuf_library` when
`MODULE.bazel` has `bazel_dep(name = "rules_cc")`. For a service it also writes a
`cc_grpc_library`, once you add `bazel_dep(name = "grpc")`.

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

Include the stubs as `greeter.grpc.pb.h`, with the path that the `.proto` file is imported by.

## Quality

### Run one check

To run one check of one target, name both:

```sh
dx lint //hello:hello
```

Use `dx format` or `dx typecheck` for the other checks. `clang_format` formats,
`clang_tidy` and `typos` lint, and `clang_syntax` typechecks: it reruns your compile
commands without writing objects. On Objective-C, `clang_tidy` and `clang_syntax`
run on macOS only.

`clang_tidy` uses the `.clang-tidy` at the workspace root instead of the config
rules_dx ships. To start from a copy of the shipped checks, run
`dx config override clang_tidy`. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy).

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

The program lists the library in `deps` for its headers and the shared library
in `dynamic_deps` to link against it. `greet_shared` builds `libgreet_shared.so`
on Linux, `libgreet_shared.dylib` on macOS and `greet_shared.dll` on Windows. Set
`shared_lib_name` for another file name.

## Tests

Name a test file `<name>_test.cpp`. `dx generate` then writes a `cc_test` for
it. These names get one too when the file has a `main` or includes GoogleTest,
Catch2 or doctest:

- `test_<name>.cpp`, `test.cpp` and `tests.cpp`
- `<name>_tests.cpp`, `<name>Test.cpp` and `<name>Tests.cpp`

Without either, such a file joins a `cc_library`.

A `cc_test` that links GoogleTest and has no test case fails. A filter that
matches nothing, or a disabled test, does not. A program without GoogleTest
passes when it returns 0.

## Coverage

`bazel coverage` and `dx coverage` work for `cc_test` with LLVM and with GCC.
GCC coverage runs on Linux x86_64 with the gcov that ships with the toolchain.
It fails when gcov reports a version, stamp or profile mismatch, corrupt data
or a missing notes file. With MSVC, the tests run without coverage.

## Debug symbols

Ship a small binary and keep its debug symbols, so you can turn the addresses
of a crash report into file names and lines. Every `cc_binary` has a
`<name>.debug_symbols` target. Compile with `-g`, and keep Bazel from stripping
the symbols:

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

Bazel prints the path of each file. The platform you build for decides which
files you get:

| Platform | Binary          | Debug symbols | Manifest                                                           |
| -------- | --------------- | ------------- | ------------------------------------------------------------------ |
| Linux    | `app`, stripped | `app.debug`   | `app.symbols.json`: build ID, `llvm-objcopy` version               |
| macOS    | `app`           | `app.dSYM`    | `app.dsym.json`: UUID, DWARF path, `dsymutil` version              |
| Windows  | `app.exe`       | `app.pdb`     | `app.pdb.json`: GUID, age, PDB name, CodeView path, linker version |

Each manifest also holds the architecture and the sha256 of the binary. Ship
this binary, and store the other two files.

To build one part, use `--output_groups=binary` or `--output_groups=symbols`.

The build fails when the binary has no debug symbols, or when the symbols belong
to another binary. A build of `//...` skips the target.
Turn the target off with the tag `no-debug_symbols`.

Look up an address with `llvm-symbolizer`:

```sh
llvm-symbolizer --obj=app.debug 0x401136
llvm-symbolizer --obj=app.dSYM/Contents/Resources/DWARF/app 0x100003f40
llvm-symbolizer --obj=app.exe --pdb=app.pdb --relative-address 0x1000
```

The lines are for Linux, macOS and Windows, in that order.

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

`dx docs` documents the public `hdrs` of each `cc_library` and
`cc_objc_library` with the pinned Doxygen. You need no setup. To build the
docs of one library, run
`bazel build //path:lib.docs`. To set the package name of a
`cc_library`, set `docs_package`:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_library")

cc_library(
    name = "lib",
    hdrs = ["lib.h"],
    docs_package = "mylib",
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

On Linux and macOS, a compile with LLVM or Xcode fails without a sandbox. See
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
