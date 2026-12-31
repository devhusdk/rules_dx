# Go

Build, run and test Go code with rules_dx.
The [Go page](https://devhusdk.github.io/rules_dx/docs/languages/go.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add a module to `go.mod`, run `go mod tidy`, then `dx generate --apply`. It loads
your `go.mod` in `MODULE.bazel`:

```starlark
go_deps = use_extension("@rules_dx//go:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//:go.mod")
```

If you copy those lines by hand, also run `bazel mod tidy`. Without Go on your
machine:

```sh
bazel run @@rules_go+//go -- mod tidy
dx generate --apply
```

After that, `dx add --apply go:<module>` adds a module and refreshes `go.sum`.

`dx generate` fills `importpath` from the module path and directory. Only modules
`go.mod` requires directly resolve, not `// indirect` ones.

Folders joined by `replace` share one `go_deps`, with one `from_file` each, so
they get one version of shared packages.

## Protobuf and gRPC

`dx generate` writes a `go_proto_library` for each `protobuf_library` whose files
set `go_package`, with `grpc = True` for services:

```starlark
load("@rules_dx//go:proto.bzl", "go_proto_library")
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "greeter_proto",
    srcs = ["greeter.proto"],
)

go_proto_library(
    name = "greeter_go_proto",
    grpc = True,
    importpath = "example.com/app/greeter",
    proto = ":greeter_proto",
)
```

The generated package has no `.go` file in your folder, so use `go mod tidy -e`,
then `dx generate --apply`. Other protoc plugins go in `compilers` as
`go_proto_compiler` targets.

## Tests

A `go_test` with no test, example, fuzz target or benchmark fails, as does one
that exits before all tests ran (also with `os.Exit(0)`, except a `TestMain` that
never calls `m.Run`). `runtime.Caller` returns paths without your checkout
folder, so compare only the end.

`go_fuzz_test` only runs under `dx fuzz`. To run
the seed inputs and `Test` functions of its `srcs`, add them to a `go_test` too.

## Quality

| Check     | Default tools                               |
| --------- | ------------------------------------------- |
| Format    | `gofumpt`                                   |
| Lint      | `errcheck`, `govet`, `staticcheck`, `typos` |
| Typecheck | `gotype`                                    |

The linters follow the `go` line of the nearest `go.mod`. Change the tools with a
`dx.tools(language = "go", ...)` tag in `MODULE.bazel`.

`dx lint //hello:hello` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`go_fuzz_test` and `go_bench`).

## Toolchain

### Go SDK

rules_dx fetches Go. To pick another version (Gazelle needs 1.27 or later):

```starlark
go = use_extension("@rules_dx//go:extensions.bzl", "go")
go.download(version = "1.27.4")
```

### cgo

cgo builds C, and C++ behind a C ABI through `cdeps`. It uses LLVM by default, or
GCC on Linux (libstdc++ links statically). It does not work on WebAssembly.

#### Windows

cgo works with no setup. Because it needs the MinGW ABI, Go targets and their C,
C++ and Rust dependencies build with MinGW, not MSVC, on Windows. To keep MSVC
(and lose cgo), add to `.bazelrc`:

```text
common --@rules_dx//go:windows_cgo=False
```

A raw rules_go `go_binary` that depends on a rules_dx `go_library` fails on
Windows with `Archive mode does not match`. Use the rules_dx `go_binary`, or add
the line above.

A platform of your own uses MinGW unless it sets
`@llvm//constraints/windows/abi:msvc`.

#### C toolchain

cgo needs a GNU-style C++ driver, so `cgo = True` fails with MSVC or clang-cl. A
repository with no C or C++ files has no C++ toolchain: add this to
`MODULE.bazel` and run `dx init --apply`:

```starlark
dx.tools(language = "cc")
```

C warnings fail the build. Turn off one with `copts`, such as
`copts = ["-Wno-unused-value"]`, and give the reason in a comment on the line
above. `warnings_as_errors = False` lets a target build until you have fixed
them. With a `select` on `cgo`, warnings don't fail the build: add `-Werror` to
`copts` in a matching `select`. C++ files get `cxxopts` instead of `copts`, so
C++ warnings fail the build only if you add `-Werror` to `cxxopts`. The Go
compiler has no warnings, so `warnings_as_errors` without cgo fails.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

### WebAssembly

```starlark
load("@rules_dx//go:defs.bzl", "go_binary", "go_test")

go_binary(
    name = "tool",
    srcs = ["main.go"],
    platforms = ["wasip1_wasm32"],
)

go_test(
    name = "tool_test",
    srcs = ["tool_test.go"],
    data = ["input.txt"],
    env = {"INPUT": "$(rlocationpath input.txt)"},
    platforms = ["wasip1_wasm32"],
)

go_binary(
    name = "page",
    srcs = ["page.go"],
    platforms = ["web_wasm32"],
)
```

`tool` is a WASI module, and `tool_test` runs under Wasmtime. It sees only your
`env`, `env_inherit` and `data`; open data by `$(rlocationpath)`. `rundir` does
nothing, `t.TempDir()` fails and there is no coverage. Write separate tests for
WASI and other platforms.

`page` runs in the browser and uses `syscall/js`. Load it with the `wasm_exec.js`
of the same SDK, `@go_sdk//:lib/wasm/wasm_exec.js`, after naming the SDK:

```starlark
go = use_extension("@rules_dx//go:extensions.bzl", "go")
go.download(
    name = "go_sdk",
    version = "1.27.4",
)
use_repo(go, "go_sdk")
```
