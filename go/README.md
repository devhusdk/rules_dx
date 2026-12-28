# Go

This directory helps you build, run and test Go code with rules_dx.
The [Go page](https://devhusdk.github.io/rules_dx/docs/languages/go.html) shows setup, every rule and the tools dx runs.

## Dependencies

Every `go_library` needs an `importpath`. `dx generate` fills it in: the
`go.mod` module path plus the directory.

To use a third-party module, add it to `go.mod`, run `go mod tidy` and then
`dx generate --apply`. It loads `go.mod` in `MODULE.bazel`:

```starlark
go_deps = use_extension("@rules_dx//go:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//:go.mod")
```

If you copy these lines by hand, also run `bazel mod tidy`, which adds the
`use_repo` for your modules.

Without Go on your machine, run `go mod tidy` with the Go that rules_dx fetches:

```sh
bazel run @@rules_go+//go -- mod tidy
```

To add another module and refresh the lock:

```sh
dx add --apply go:github.com/google/go-cmp
```

An import from a module that `go.mod` requires directly resolves to
`@<repo>//<package>`. A module required only as `// indirect` fails, with a
hint to require it directly.

If a `go.mod` replaces a module with another folder of the repository
(`replace example.com/lib => ../lib`), both folders share one `go_deps` with one
`from_file` each, so a program gets one version of every package they share.
`dx generate` wires them that way. If you wire them by hand, put both `from_file`
lines on the same `go_deps`.

## Protobuf and gRPC

`dx generate` writes a `go_proto_library` for each `protobuf_library` whose
`.proto` files set `go_package`. It sets `grpc = True` when they have a service:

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
    deps = [
        "@org_golang_google_grpc//:grpc",
        "@org_golang_google_grpc//codes",
        "@org_golang_google_grpc//status",
    ],
)
```

The generated package has no `.go` file in your folder, so `go mod tidy` stops with
`cannot find module providing package example.com/app/greeter`. Add `-e` to write
`go.mod` and `go.sum` anyway, then run `dx generate --apply`:

```sh
go mod tidy -e
```

To run other protoc plugins, list their `go_proto_compiler` targets in `compilers`.

## Tests

A `go_test` without a test, example, fuzz target or benchmark fails. A filter
that matches nothing, an empty shard or a skipped test does not.

A test that ends the process before all tests have run fails, also with
`os.Exit(0)`. A `TestMain` that calls `os.Exit(0)` without `m.Run` still passes.

`runtime.Caller` returns a path without the folder of your checkout, such as
`logger_test.go`. With `go test` it is an absolute path. In a test, compare only
the end of the path.

## Quality

| Check     | Default tools                               |
| --------- | ------------------------------------------- |
| Format    | `gofumpt`                                   |
| Lint      | `errcheck`, `govet`, `staticcheck`, `typos` |
| Typecheck | `gotype`                                    |

`errcheck`, `govet` and `staticcheck` follow the `go` line of the nearest
`go.mod`, so they ask for no feature that is newer than that version. Without a
`go.mod` they follow the Go SDK.

To change the tools, add a `dx.tools(language = "go", ...)` tag to `MODULE.bazel`.

To run one check of one target, name both:

```sh
dx lint //hello:hello
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Go target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `go_fuzz_test` and `go_bench`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Toolchain

### Go SDK

rules_dx fetches its own Go. To pick another version, name it in your
`MODULE.bazel`:

```starlark
go = use_extension("@rules_dx//go:extensions.bzl", "go")
go.download(version = "1.27.4")
```

Building Gazelle from source needs Go 1.27 or later.

### cgo

cgo builds C sources, and C++ through `cdeps` behind a C ABI. It works with
LLVM, the default, and with GCC on Linux x86_64 and arm64. Under GCC,
libstdc++ links statically. cgo does not work on WebAssembly.

#### Windows

cgo works on Windows x86_64 and arm64 with no setup.

Your other targets use the MSVC ABI, and cgo needs the MinGW (GNU) ABI. So Go
targets, and their C, C++ and Rust dependencies, build for Windows with MinGW.
The first build on Windows compiles the MinGW runtime libraries once.

To keep MSVC for Go targets, add this line to `.bazelrc`. `cgo = True` then
fails on Windows:

```text
common --@rules_dx//go:windows_cgo=False
```

A raw rules_go `go_binary` that depends on a rules_dx `go_library` fails on
Windows with `Archive mode does not match`. Use the rules_dx `go_binary`, or add
the line above.

This applies to the rules_dx Windows platforms. A platform of your own uses the
MinGW ABI unless it sets `@llvm//constraints/windows/abi:msvc`.

#### C toolchain

cgo needs a GNU-style C++ driver. With `cgo = True`, an MSVC or clang-cl
toolchain fails at analysis, the step where Bazel reads BUILD files before it
runs anything, so a package never builds without cgo by mistake.

In a repository without C or C++ files, Bazel uses no C++ toolchain, and
`cgo = True` fails at analysis. To use it, add this line to `MODULE.bazel` and
run `dx init --apply`:

```starlark
dx.tools(language = "cc")
```

With `cgo = True`, a warning in the C or C++ sources of the target fails the
build. Set `warnings_as_errors = False` on the target to allow warnings.

When `cgo` is a `select`, C and C++ warnings do not fail the build. Add
`-Werror` to `copts` in a `select` with the same conditions to change that.
`warnings_as_errors = True` fails on such a target.

The Go compiler has no warnings, so a target without cgo that sets
`warnings_as_errors` fails.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

### WebAssembly

To build a module, set `platforms`:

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

`tool` is a WASI module. `tool_test` runs under the pinned Wasmtime. It sees
only the `env` entries, `env_inherit` variables and `data` files you declare.
Open a data file by its `$(rlocationpath)`. `rundir` has no effect, and there is
no temporary directory, so `t.TempDir()` fails.

A test is for WASI or for other platforms, not both: write one `go_test` for
each. It measures no coverage.

`page` is a module for the browser. Go code there talks to the page through
`syscall/js`. The page loads the module with the `wasm_exec.js` of the same Go
SDK. To use that file, give the SDK a name in your `MODULE.bazel`:

```starlark
go = use_extension("@rules_dx//go:extensions.bzl", "go")
go.download(
    name = "go_sdk",
    version = "1.27.4",
)
use_repo(go, "go_sdk")
```

The label is then `@go_sdk//:lib/wasm/wasm_exec.js`. No `go_test` runs in a
browser.
