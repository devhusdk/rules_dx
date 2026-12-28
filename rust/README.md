# Rust

This directory helps you build, run and test Rust code with rules_dx.
The [Rust page](https://devhusdk.github.io/rules_dx/docs/languages/rust.html) shows setup, every rule and the tools dx runs.

## Dependencies

Crates come from `Cargo.toml` and `Cargo.lock` through a crate hub: a
repository that Bazel generates with one target per crate. Declare it in
`MODULE.bazel`. `dx init --apply` writes it for a `Cargo.toml` at the
repository root:

```starlark
cargo = use_extension("@rules_dx//rust:extensions.bzl", "cargo")
cargo.from_cargo(
    name = "crates",
    cargo_lock = "//:Cargo.lock",
    cargo_toml = "//:Cargo.toml",
    incompatible_no_root_alias_targets = True,
    incompatible_no_root_crate_data = True,
    platform_triples = [
        "aarch64-apple-darwin",
        "aarch64-apple-ios",
        "aarch64-apple-ios-sim",
        "aarch64-linux-android",
        "aarch64-pc-windows-gnullvm",
        "aarch64-pc-windows-msvc",
        "aarch64-unknown-linux-gnu",
        "aarch64-unknown-linux-musl",
        "armv7-linux-androideabi",
        "wasm32-unknown-unknown",
        "wasm32-wasip1",
        "x86_64-apple-darwin",
        "x86_64-apple-ios",
        "x86_64-linux-android",
        "x86_64-pc-windows-gnullvm",
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "x86_64-unknown-linux-musl",
    ],
)
use_repo(cargo, "crates")
```

`platform_triples` lists every platform that rules_dx supports.
A Windows build from Linux or macOS uses the `gnullvm` triples. A Windows host uses `msvc`.

To add a crate and refresh the lock:

```sh
dx add --apply crates:anyhow
```

In a `BUILD.bazel` file, load the crate data of a Cargo package from
`@crates//<name>:data.bzl`, where `<name>` is the `[package] name` in its
`Cargo.toml`:

```python
load("@crates//my-app:data.bzl", "aliases", "all_crate_deps")
load("@rules_dx//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "my_app",
    srcs = ["src/lib.rs"],
    aliases = aliases(),
    deps = all_crate_deps(normal = True),
)

rust_test(
    name = "my_app_test",
    crate = ":my_app",
    deps = all_crate_deps(normal_dev = True),
)
```

`all_crate_deps` takes `normal`, `normal_dev` and `build`. Proc macros come
with the other dependencies, and so do the path dependencies of the workspace.
To list those in `deps` yourself, as `dx generate` does, add
`cargo_only = True`. To name one crate, use `@crates//<crate>`, such as
`@crates//serde`.

To change a dependency, edit `Cargo.toml`, then update `Cargo.lock`:

```sh
dx update --apply crates
```

The build fails when `Cargo.lock` has no version that `Cargo.toml` requires.

## Migrate from crate_universe

Move a workspace from the rules_rust crate_universe hub to the rules_dx crate
hub:

1. In `MODULE.bazel`, change the hub tag to the `cargo.from_cargo` tag of
   [Dependencies](#dependencies):
   - `use_extension("@rules_rust//crate_universe:extensions.bzl", "crate")`
     becomes `use_extension("@rules_dx//rust:extensions.bzl", "cargo")`.
   - `manifests` becomes `cargo_toml`, the workspace `Cargo.toml`.
   - `cargo_lockfile` becomes `cargo_lock`.
   - `supported_platform_triples` becomes `platform_triples`.
   - Delete `lockfile` and the `cargo-bazel-lock.json` file it names.
   - Keep `annotation` tags on the new binding, such as `cargo.annotation`.
2. Move each `crate.spec` into `[dependencies]` of a `Cargo.toml`, then delete
   the `crate.spec` and `crate.from_specs` tags. The crate hub has no `spec`
   tag.
3. Delete the `crates_vendor` targets and the directories they wrote. The crate
   hub does not support vendored crates.
4. Delete the `bazel_dep` lines for `rules_rust`, `rules_rust_prost` and
   `rules_rust_wasm_bindgen`, and every `rust.toolchain` tag. To keep a
   toolchain of your own, declare it as in
   [Another Rust version](#another-rust-version). Replace
   `@rules_rust//rust/settings:<setting>` with `@rules_dx//rust:<setting>`, as
   in [Compiler flags](#compiler-flags), and `@rules_rust//rust/runfiles` with
   `@rules_dx//rust:runfiles`. Load `rust_proto_library` and
   `rust_proto_transform` from `@rules_dx//rust:proto.bzl` in place of
   `rust_prost_library` and `rust_prost_transform`.
5. In each `BUILD.bazel` file, change the hub loads:

   | Before                                                    | After                                                           |
   | --------------------------------------------------------- | --------------------------------------------------------------- |
   | `load("@crates//:defs.bzl", "aliases", "all_crate_deps")` | `load("@crates//<name>:data.bzl", "aliases", "all_crate_deps")` |
   | `all_crate_deps(normal = True, package_name = "<name>")`  | `all_crate_deps(normal = True)`                                 |
   | `proc_macro_deps = all_crate_deps(proc_macro = True)`     | delete it                                                       |
   | `crate_deps(["serde"])`                                   | `["@crates//serde"]`                                            |
   | `@crates//:serde`                                         | `@crates//serde`                                                |

6. Keep your `rust_*` targets and their
   `load("@rules_dx//rust:defs.bzl", ...)` lines.
7. If your network allows only listed hosts, allow `github.com`. Every
   workspace that uses rules_dx, with or without Rust code, fetches the
   rules_rust fork from
   `https://github.com/hermeticbuild/rules_rust/releases`.
8. Build and test:

   ```sh
   dx test //...
   ```

## Generate

### Protocol Buffers and gRPC

`rust_proto_library` turns a `protobuf_library` into a Rust crate of prost
messages:

```starlark
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")
load("@rules_dx//rust:defs.bzl", "rust_binary")
load("@rules_dx//rust:proto.bzl", "rust_proto_library")

protobuf_library(
    name = "user_proto",
    srcs = ["user.proto"],
)

rust_proto_library(
    name = "user_rust_proto",
    proto = ":user_proto",
)

rust_binary(
    name = "app",
    srcs = ["main.rs"],
    deps = [
        ":user_rust_proto",
        "@rules_dx//rust:prost",
    ],
)
```

The crate is named after the `protobuf_library`, so `main.rs` starts with
`use user_proto::`. When the proto has a `service`, the crate also holds its
tonic client and server. Add `data = ["@rules_dx//rust:tonic_runtime"]` to the
`protobuf_library` and `@rules_dx//rust:tonic` to the `deps` of the code that
serves or calls it.

`dx generate` writes these targets and entries for you. `rust_proto_transform`,
from the same file, adds compiler options or extra sources to one
`protobuf_library`: list it in the library's `data`.

## Quality

### Run one check

To run one check of one target, name both:

```sh
dx lint //hello:hello
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Rust target also declares its checks as targets: `<name>.format`, `<name>.lint`
and `<name>.typecheck`. For `rust_fuzz_test` and `rust_bench`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

### Warnings and unsafe code

Rustc warnings fail the build. On one target, set `warnings_as_errors = False`
to allow them.

`dx lint` denies `unsafe` code. Set `allow_unsafe_code = True` on a target that
needs it, and write a `// SAFETY:` comment on each `unsafe` block. See
[Quality tools](../docs/cli/commands/quality-tools.md#rust) for the other rules.

## Files read at compile time

A macro that reads a file at compile time only sees the files in
`compile_data`. `dx generate` adds the files of `include_str!`,
`include_bytes!` and `include!`. When a crate uses `askama`, it also adds the
`templates` folder, or the `dirs` of your `askama.toml`. For other macros, add
the files yourself, and `dx generate` keeps them:

```python
compile_data = glob(["assets/**"]),
```

When the folder has its own `BUILD.bazel`, `glob` finds nothing there. Name the
target of that folder in place of the `glob`.

A path that starts with `env!("CARGO_MANIFEST_DIR")` works too:

```rust
const PRICES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/prices.txt"));
```

In a test, `CARGO_MANIFEST_DIR` is the path of the package from the repository
root, and `include_str!` does not find the file there. `dx generate` adds this
line to a test that includes a file this way:

```python
rustc_env = {"CARGO_MANIFEST_DIR": "$${pwd}/path/to/package"},
```

Add the line yourself when the include is inside a `macro_rules!` macro. A test
cannot include a file this way and also use `env!("CARGO_MANIFEST_DIR")` for
something else, because the build refuses a test that contains the path of the
build folder. In such a test, write the path from the source file:
`include_str!("prices.txt")`.

### SQLx

`sqlx::query!` and `sqlx::query_as!` read the `.sqlx` folder that
`cargo sqlx prepare` writes, and run Cargo to find it. Add both to the crate
that has the queries:

```python
compile_data = glob([".sqlx/*.json"]) + [
    "Cargo.toml",
    "@rules_dx//rust:cargo_binary",
],
rustc_env = {"CARGO": "$(execpath @rules_dx//rust:cargo_binary)"},
```

`sqlx::migrate!` and `#[sqlx::test]` read the migrations. `dx generate` makes a
target for them. Add it to each crate that uses one of the two macros:

```python
compile_data = ["//migrations:sql"],
```

SQLite also needs a patch, because the build script of `libsqlite3-sys` keeps
the path of its folder, and the build refuses that. Save this as
`libsqlite3-sys.patch` at the repository root:

```diff
--- a/build.rs
+++ b/build.rs
@@ -146,1 +146,1 @@
-                let dir = format!("{}/{lib_name}", env!("CARGO_MANIFEST_DIR"));
+                let dir = format!("{}/{lib_name}", env::var("CARGO_MANIFEST_DIR").unwrap());
```

Name it in `MODULE.bazel`:

```starlark
cargo.annotation(
    crate = "libsqlite3-sys",
    patch_args = ["-p1"],
    patches = ["//:libsqlite3-sys.patch"],
)
```

The line number is that of version 0.40.0.

## Build scripts

`dx generate` writes a `rust_build_script` for each `build.rs` and adds it to
the `deps` of the crate. In a Bazel build, the script can write only to the
folder in `OUT_DIR`. A script that writes into the source folder, such as one
that updates shell completions or man pages, stops the build with
`No such file or directory` or `ReadOnlyFilesystem`.

Let the script use `OUT_DIR` when the source folder is not there. Cargo still
updates the files, and Bazel builds the crate. Do not add the folder to the
`data` of the script:

```rust
//! Writes the table.

use std::env;
use std::fs;
use std::io::Result;
use std::path::{Path, PathBuf};

fn main() -> Result<()> {
    let source = Path::new("gen");
    let dir = if source.is_dir() {
        source.to_path_buf()
    } else {
        PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default())
    };
    fs::write(dir.join("table.txt"), "1")
}
```

A script that reads a file outside its own package needs the file in `data`.
Export the file in the `BUILD.bazel` of its folder:

```python
exports_files(["table.txt"])
```

Then add it to the `rust_build_script`:

```python
data = ["//shared:table.txt"],
```

Cargo finds this file at `../shared/table.txt`. In a Bazel build, it is at
`../_main/shared/table.txt`: `_main` stands for the root of your workspace. Let
the script try both:

```rust
//! Copies the shared table.

use std::env;
use std::fs;
use std::io::Result;
use std::path::{Path, PathBuf};

fn main() -> Result<()> {
    let cargo = Path::new("../shared/table.txt");
    let source = if cargo.exists() {
        cargo
    } else {
        Path::new("../_main/shared/table.txt")
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    fs::copy(source, out.join("table.txt")).map(|_| ())
}
```

When the crate compiles without the script, you can leave it out of the Bazel
build instead. Delete the `rust_build_script` and its name in each `deps`. Then
add this line to the same `BUILD.bazel` file, so `dx generate` does not write
them again:

```starlark
# gazelle:exclude build.rs
```

## Tests

A `rust_test` without a `#[test]` or `#[bench]` function fails, and so does a
`rust_wasm_bindgen_test` without a `#[wasm_bindgen_test]` function. A filter
that matches nothing, an empty shard or an ignored test does not. With
`use_libtest_harness = False`, your own `main` decides what fails.

A file that starts with a `#![cfg(...)]` line can compile to no tests, for
example when its feature is off. Set `allow_empty = True` on such a
`rust_test`. `dx generate` writes it for you.

`dx generate` adds a unit `rust_test` when it sees a test, or a macro or derive
under `#[cfg(test)]` that may write one. When only a macro or derive outside
`#[cfg(test)]` writes your tests, add the `rust_test` yourself. `dx generate`
then keeps it.

When a test compiles the sources of a library itself instead of using `crate`,
name the library in `coverage_lib`. Coverage then counts those sources as
production code. `dx generate` writes it for you:

```python
load("@rules_dx//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "parser",
    srcs = ["src/lib.rs"],
)

rust_test(
    name = "parser_test",
    srcs = [
        "src/lib.rs",
        "src/tests.rs",
    ],
    coverage_lib = ":parser",
)
```

When a test runs a program of its own Cargo package, name the program in
`cargo_binaries`. The test then finds its path in `CARGO_BIN_EXE_<name>`, as
with `cargo test`. `dx generate` writes it for you when the test names the
program, as in `env!("CARGO_BIN_EXE_greet")` or `cargo_bin("greet")`. When the
test works out the name as it runs, `dx generate` lists every program of the
package. If the test is in a folder with its own `BUILD.bazel`, write
`cargo_binaries` yourself, and make the program visible to that folder:

```python
load("@rules_dx//rust:defs.bzl", "rust_binary", "rust_test")

rust_binary(
    name = "greet",
    srcs = ["src/main.rs"],
)

rust_test(
    name = "cli_test",
    srcs = ["tests/cli.rs"],
    cargo_binaries = {"greet": ":greet"},
)
```

`env!` gives a path from the folder where the test starts. To run the program
from another folder, read the full path with `std::env::var`. With
`use_libtest_harness = False`, that path also starts at the folder of the test,
so join it to `std::env::current_dir()` first.

## Debug symbols and SBOM

Every `rust_binary` also has two targets that are built only when you name
them:

```sh
bazel build //pkg:app.debug_symbols
bazel build //pkg:app.sbom
```

- `<name>.debug_symbols`: the binary to ship and its
  [debug symbols](../cc/README.md#debug-symbols) in a separate file. Compile
  the binary with `rustc_flags = ["-Cdebuginfo=2", "-Cstrip=none"]`.
- `<name>.sbom`: an SPDX [list of the crates](../deploy/README.md#sbom) in the
  binary. Turn it off with the tag `no-sbom`.

## Bench and fuzz

`rust_bench` runs a criterion benchmark for `dx bench`:

```python
load("@rules_dx//rust:defs.bzl", "rust_bench")

rust_bench(
    name = "parse_bench",
    srcs = ["parse_bench.rs"],
    deps = ["@crates//criterion"],
)
```

It is a `rust_test` built with the `dx_bench` crate feature and tagged
`dx-bench`. It builds without the libtest harness, so criterion's own `main`
runs. For nightly `#[bench]` functions, set `use_libtest_harness = True`, add
a nightly toolchain to your `MODULE.bazel`, and build with
`--@rules_dx//rust:toolchain=nightly`:

```starlark
rust = use_extension("@rules_dx//rust:extensions.bzl", "rust")
rust.toolchain(
    name = "nightly",
    version = "nightly/2026-12-01",
)
```

The test runs the binary with `--bench --output-format bencher` and keeps
criterion's files (`CRITERION_HOME`) in the undeclared outputs. It turns each
`test NAME ... bench: N ns/iter (+/- M)` line into a row of `dx-bench.json`.
`rust/tests/fixtures/bench` is a full example.

`rust_fuzz_test` builds a libFuzzer binary for
[`dx fuzz`](../docs/cli/commands/fuzz.md). Add `libfuzzer-sys` to your
`Cargo.toml` and its crate to `deps`:

```python
load("@rules_dx//rust:defs.bzl", "rust_fuzz_test")

rust_fuzz_test(
    name = "parse_fuzz",
    srcs = ["parse_fuzz.rs"],
    deps = [
        ":my_app",
        "@crates//libfuzzer-sys",
    ],
)
```

The source is `#![no_main]` and passes the input to your code:

```rust
//! Fuzzes the parser.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    my_app::parse(data);
});
```

## Toolchain

### Another Rust version

rules_dx brings a tested Rust version. To build with another one, name it in
your `MODULE.bazel`:

```starlark
rust = use_extension("@rules_dx//rust:extensions.bzl", "rust")
rust.toolchain(version = "1.98.0")
```

A version is a release such as `1.98.0`, or `beta/<date>` or `nightly/<date>`.

To build with more than one version, give each extra tag a `name` and choose it
for one build with `--@rules_dx//rust:toolchain=<name>`:

```starlark
rust.toolchain(version = "1.98.0")
rust.toolchain(
    name = "nightly",
    version = "nightly/2026-12-01",
)
```

`rust.use_toolchain(name = "nightly")` makes that one the default for every
build.

### Compiler flags

To give every Rust target a compiler flag, add it to your `.bazelrc`:

```text
build --@rules_dx//rust:extra_rustc_flag=-Ctarget-cpu=x86-64-v3
build --@rules_dx//rust:lto=thin
```

| Setting                                   | What it sets                                                                           |
| ----------------------------------------- | -------------------------------------------------------------------------------------- |
| `extra_rustc_flag`                        | A `rustc` flag for your code and its crates. Repeat it for more flags.                 |
| `extra_exec_rustc_flag`                   | The same for programs that run during the build, such as build scripts.                |
| `extra_rustc_env`, `extra_exec_rustc_env` | An environment variable for `rustc`, as `NAME=value`.                                  |
| `per_crate_rustc_flag`                    | A `rustc` flag for some crates, as `<path or label prefix>@<flag>`.                    |
| `clippy_flag`                             | A Clippy flag.                                                                         |
| `codegen_units`                           | How many parts `rustc` splits a crate into. `-1` leaves it to `rustc`.                 |
| `lto`                                     | Link-time optimization: `unspecified`, `manual`, `off`, `thin_local`, `thin` or `fat`. |

For one target, set `rustc_flags` on it instead.

To find files at run time, use the `runfiles` crate from `@rules_dx//rust:runfiles`.

### Edition

Targets build with Rust edition 2024. To use another edition, set `edition`
on the target, for example `edition = "2021"`. In a package with a
`Cargo.toml`, `dx generate` copies its `edition` to the targets.

### Name, version and description

`env!("CARGO_PKG_NAME")` is the name of the target. `clap` prints it, the
version and the description for `--version` and `--help`.

`dx generate` copies the version and description from `Cargo.toml`, and keeps
them up to date:

```python
rust_binary(
    name = "tool",
    srcs = ["src/main.rs"],
    rustc_env = {"CARGO_PKG_DESCRIPTION": "A small tool"},
    version = "1.2.3",
)
```

Without them, the version is `0.0.0` and the description is empty. When the
Cargo package has another name than the target, add `CARGO_PKG_NAME` to
`rustc_env`.

### WebAssembly

`rust_binary` builds native or WASI output: leave `platforms` out for a native
binary, or set `platforms = ["wasip1_wasm32"]` for a WASI module.
`rust_wasm_bindgen_binary` builds a browser module.

```python
load("@rules_dx//rust:defs.bzl", "rust_binary", "rust_test")
load("@rules_dx//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_binary")

rust_binary(
    name = "tool",
    srcs = ["main.rs"],
)

rust_wasm_bindgen_binary(
    name = "tool_web",
    srcs = ["main.rs"],
)

rust_binary(
    name = "tool_wasi",
    srcs = ["main.rs"],
    platforms = ["wasip1_wasm32"],
)

rust_test(
    name = "tool_wasi_test",
    srcs = ["tool_test.rs"],
    data = ["input.txt"],
    env = {"TOOL_INPUT": "$(rlocationpath input.txt)"},
    platforms = ["wasip1_wasm32"],
)
```

`dx coverage` runs Wasm and browser tests but reports no coverage for them.

### Native

Build the native binary as usual:

```sh
bazel build //pkg:tool
```

On a libstdc++ platform, such as `@rules_dx//qt:qt_linux_x86_64`, crates build
without the static C++ runtime, and binaries and tests link LLVM libunwind.
Build `<name>` there; the `<name>_upstream` targets are incompatible.

A `cc_library` in `deps` or `link_deps` links from its static archive. Keep
Rustc sandboxed, which is Bazel's default. When Rustc runs unsandboxed on Linux,
for example under `--spawn_strategy=local`, a local fallback or on a Windows
host building for Linux, the linker can take the library's `.so` instead, and
the binary fails with `cannot open shared object file`. If the sandbox is off,
set `linkstatic = True` on those `cc_library` targets.

A Windows program finds a DLL that lies next to it. List the DLLs in
`runtime_dlls` of a `rust_binary` or `rust_test`:

```python
load("@rules_dx//platforms:defs.bzl", "platform_select")
load("@rules_dx//rust:defs.bzl", "rust_binary")

rust_binary(
    name = "viewer",
    srcs = ["main.rs"],
    runtime_dlls = platform_select({
        "windows": ["//third_party/codec:codec.dll"],
        "default": [],
    }),
)
```

Two DLLs with the same file name fail the build.

To pass options to the linker, set `linkopts`. `platform_select` picks them per
platform:

```python
load("@rules_dx//platforms:defs.bzl", "platform_select")
load("@rules_dx//rust:defs.bzl", "rust_binary")

rust_binary(
    name = "agent",
    srcs = ["main.rs"],
    linkopts = platform_select({
        "android": ["-llog"],
        "windows": ["/STACK:4194304"],
        "default": [],
    }),
)
```

`linkopts` on a `rust_library` or `rust_static_library` reach every program that
links it.

To name a file in `linkopts`, such as a linker script, list it in
`additional_linker_inputs` too:

```python
rust_binary(
    name = "firmware",
    srcs = ["main.rs"],
    additional_linker_inputs = ["app.lds"],
    linkopts = ["-Wl,-T,$(execpath app.lds)"],
)
```

### Browser

`rust_wasm_bindgen_binary` builds for `wasm32-unknown-unknown` and emits
the JavaScript bindings: `<name>.js`, `<name>_bg.wasm` and the type
declarations. The files are in the folder `<name>_bindgen` of the package in
`bazel-bin`. Guard browser-only code with
`#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]`. When no dep
brings the `wasm_bindgen` crate, it is added to `deps`, so
`use wasm_bindgen::prelude::*` works without another `bazel_dep`. When a dep
already brings it, it is not added; a binary that also uses it in its own code
lists `@rules_dx//rust:wasm_bindgen` in `deps`.

`dx check` and `dx lint` check a library for your machine, so they skip the
code behind this condition. To lint it, run
`dx lint --hosts=web_wasm32 //your/package/...`.

In a library, put the crate behind the same condition. Otherwise `dx check`
reports it as unused:

```starlark
load("@rules_dx//rust:defs.bzl", "rust_library")

rust_library(
    name = "page",
    srcs = ["page.rs"],
    deps = select({
        "@platforms//cpu:wasm32": ["@rules_dx//rust:wasm_bindgen"],
        "//conditions:default": [],
    }),
)
```

The condition needs the `platforms` module. `dx generate --apply` adds it to
`MODULE.bazel`. `dx check` does not list findings in the browser-only code of a
library.

The bindings load in a browser as an ES module. For another place, set `target`
to `bundler`, `nodejs`, `no-modules` or `deno`. `bindgen_flags` go to the
wasm-bindgen program:

```python
load("@rules_dx//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_binary")

rust_wasm_bindgen_binary(
    name = "tool_node",
    srcs = ["main.rs"],
    bindgen_flags = ["--weak-refs"],
    target = "nodejs",
)
```

The crate exports the functions that have `#[wasm_bindgen]`. It also needs a
`main`, which can be empty:

```rust
//! Greets from WebAssembly.

use wasm_bindgen::prelude::wasm_bindgen;

/// Returns a greeting.
#[wasm_bindgen]
#[must_use]
pub fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}

fn main() {}
```

#### Use it in a web page

`javascript_web_app` puts your page, the bindings and the `.wasm` file in one
folder. `javascript_web_server` serves that folder:

```python
load("@rules_dx//javascript:defs.bzl", "javascript_web_app", "javascript_web_server")

javascript_web_app(
    name = "site",
    bindgen = ":tool_web",
    html = "index.html",
)

javascript_web_server(
    name = "server",
    app = ":site",
)
```

In `index.html`, import the bindings by their file name and wait for the
default export, which loads the `.wasm` file:

```html
<p id="greeting"></p>
<script type="module">
  import init, { greet } from "./tool_web.js";
  await init();
  document.getElementById("greeting").textContent = greet("Ada");
</script>
```

Start the server and open <http://127.0.0.1:8000>:

```sh
dx run //web:server
```

It only listens on your machine. To pick another port, set `port`, or pass it
when you start the server with `dx run //web:server -- --port 9000`.

To serve other files with the page, map each one to its path in `assets`, such
as `assets = {"logo.svg": "images/logo.svg"}`.

#### Use it in Node.js

Build with `target = "nodejs"`, then wrap the target in a
`javascript_wasm_bindgen_library` so JavaScript targets can depend on it:

```python
# gazelle:resolve javascript nodeapp/tool_node_bindgen/tool_node :tool_node_js

load("@rules_dx//javascript:defs.bzl", "javascript_binary", "javascript_wasm_bindgen_library")
load("@rules_dx//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_binary")

rust_wasm_bindgen_binary(
    name = "tool_node",
    srcs = ["main.rs"],
    target = "nodejs",
)

javascript_wasm_bindgen_library(
    name = "tool_node_js",
    bindgen = ":tool_node",
)

javascript_binary(
    name = "greet",
    srcs = ["greet.mjs"],
    data = [":tool_node_js"],
)
```

The first line tells `dx generate` which target the import comes from. It names
the module by its path from the workspace root, without `.js`. This is the
`BUILD.bazel` of the folder `nodeapp`, and `greet.mjs` is next to it:

```js
import { greet } from "./tool_node_bindgen/tool_node.js";

process.stdout.write(`${greet("Ada")}\n`);
```

```sh
dx run //nodeapp:greet
```

#### Test it in a browser

To test browser code, write `#[wasm_bindgen_test]` cases in a file with a
`fn main`:

```python
load("@rules_dx//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_test")

rust_wasm_bindgen_test(
    name = "browser_test",
    srcs = ["browser_test.rs"],
)
```

The file becomes `crate_root`. `deps`, `proc_macro_deps` and `crate_root` go
to the test crate. To run the cases of an existing browser binary instead, set
`crate = ":tool_web"` in place of `srcs`.

Browser tests run in a Firefox that Bazel fetches, on every platform Rust
supports, and never remotely. A build without a browser test fetches no browser. A Linux host needs GTK 3.

#### Your own wasm-bindgen version

The wasm-bindgen program and the `wasm_bindgen` crate must have the same
version. When your `Cargo.lock` holds another version than rules_dx brings, the
build says that the schema versions differ. Take the program from your own
crates then. Add it to your `Cargo.toml`:

```toml
[dependencies]
wasm-bindgen = "=0.2.130"
wasm-bindgen-cli = "=0.2.130"
wasm-bindgen-test = "=0.3.80"
```

Build its programs in your `MODULE.bazel`:

```starlark
cargo.annotation(
    crate = "wasm-bindgen-cli",
    gen_binaries = [
        "wasm-bindgen",
        "wasm-bindgen-test-runner",
    ],
)
```

Then name them in your `.bazelrc`:

```text
common --@rules_dx//rust:wasm_bindgen=@crates//wasm-bindgen
common --@rules_dx//rust:wasm_bindgen_cli=@crates//wasm-bindgen-cli__wasm-bindgen
common --@rules_dx//rust:wasm_bindgen_test=@crates//wasm-bindgen-test
common --@rules_dx//rust:wasm_bindgen_test_runner=@crates//wasm-bindgen-cli__wasm-bindgen-test-runner
```

### WASI

With `platforms = ["wasip1_wasm32"]`, `rust_binary` outputs one `.wasm` file
for `wasm32-wasip1`. Building it fetches no runtime. To build a plain
`rust_binary` for WASI:

```sh
dx build --platform wasip1_wasm32 //pkg:tool
```

`rust_test` with the same `platforms` runs the test crate under Wasmtime.
`srcs` or `crate` must build one test module. The guest sees only the `args`,
`env` entries, `env_inherit` variables and `data` files you declare, and
`--test_filter` reaches its test harness. Read a data file at `/` plus its `$(rlocationpath)`:

```rust
let path = std::env::var("TOOL_INPUT").unwrap();
let input = std::fs::read_to_string(format!("/{path}")).unwrap();
```

A test is for WASI or for other platforms, not both: write one `rust_test` for
each. Proc macros and build scripts still build for the execution platform.
`coverage_lib` and `runtime_dlls` are for native tests: on a WASI test they are
an error.

To check a built WASI binary from the outside, write a native `rust_test`:

1. Put `@rules_dx//rust:wasmtime` and the module in `data`.
2. Put `@rules_dx//rust:wasi_run` in `deps`.
3. Pass their `$(rootpath)` values in `env`.
4. Call `wasi_run::run(runtime, module, args, env, preopens)`, which returns
   `Result<Output, String>`, and assert on the exit code, stdout and stderr.

## Platforms

### Target triples

`bazel_dep(name = "rules_dx")` brings the `wasm32-unknown-unknown` and
`wasm32-wasip1` toolchains. Browser and WASI builds need no toolchain tag in
your `MODULE.bazel`.
