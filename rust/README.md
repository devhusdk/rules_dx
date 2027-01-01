# Rust

Build, run and test Rust with rules_dx. The
[Rust page](https://devhusdk.github.io/rules_dx/docs/languages/rust.html) has setup, every rule and the tools dx runs.

## Dependencies

Crates come from `Cargo.toml` and `Cargo.lock` through a crate hub in
`MODULE.bazel`. `dx init --apply` writes it for a root `Cargo.toml`:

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

A Windows build from Linux or macOS uses the `gnullvm` triples. A Windows host uses `msvc`.

Add a crate with `dx add --apply crates:anyhow`. After you edit `Cargo.toml`
yourself, run `dx update --apply crates`. The build fails when `Cargo.lock` has
no version that `Cargo.toml` requires.

In a `BUILD.bazel` file, load the crate data of your package, named after its
`[package] name`:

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

`all_crate_deps` takes `normal`, `normal_dev` and `build`, and includes proc
macros and workspace path dependencies. Add `cargo_only = True` to list the
path dependencies yourself, as `dx generate` does. Name one crate as
`@crates//serde`.

## Migrate from crate_universe

1. In `MODULE.bazel`, switch to the `cargo.from_cargo` tag above:
   - `use_extension("@rules_rust//crate_universe:extensions.bzl", "crate")`
     becomes `use_extension("@rules_dx//rust:extensions.bzl", "cargo")`.
   - `manifests` becomes `cargo_toml`, `cargo_lockfile` becomes `cargo_lock`,
     and `supported_platform_triples` becomes `platform_triples`.
   - Delete `lockfile` and its `cargo-bazel-lock.json`. Keep `annotation` tags,
     such as `cargo.annotation`.
2. Move each `crate.spec` into `[dependencies]` of a `Cargo.toml`, then delete
   the `spec` and `from_specs` tags.
3. Delete `crates_vendor` targets and their folders. Vendored crates are not
   supported.
4. Delete the `bazel_dep` lines for `rules_rust`, `rules_rust_prost` and
   `rules_rust_wasm_bindgen`, and every `rust.toolchain` tag (see
   [Another Rust version](#another-rust-version) to keep your own). Then
   replace:
   - `@rules_rust//rust/settings:<setting>` with `@rules_dx//rust:<setting>`
   - `@rules_rust//rust/runfiles` with `@rules_dx//rust:runfiles`
   - `rust_prost_library` and `rust_prost_transform` with `rust_proto_library`
     and `rust_proto_transform` from `@rules_dx//rust:proto.bzl`
5. In each `BUILD.bazel`, change the hub loads:

   | Before                                                    | After                                                           |
   | --------------------------------------------------------- | --------------------------------------------------------------- |
   | `load("@crates//:defs.bzl", "aliases", "all_crate_deps")` | `load("@crates//<name>:data.bzl", "aliases", "all_crate_deps")` |
   | `all_crate_deps(normal = True, package_name = "<name>")`  | `all_crate_deps(normal = True)`                                 |
   | `proc_macro_deps = all_crate_deps(proc_macro = True)`     | delete it                                                       |
   | `crate_deps(["serde"])`                                   | `["@crates//serde"]`                                            |
   | `@crates//:serde`                                         | `@crates//serde`                                                |

6. If your network only allows listed hosts, allow `github.com`: every rules_dx
   workspace fetches the rules_rust fork from
   `https://github.com/hermeticbuild/rules_rust/releases`.
7. Run `dx test //...`.

## Generate

### Protocol Buffers and gRPC

`rust_proto_library` turns a `protobuf_library` into a crate of prost messages.
`dx generate` writes these targets for you.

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

The crate is named after the `protobuf_library`: `use user_proto::`. With a
`service`, it also holds the tonic client and server. Then add
`data = ["@rules_dx//rust:tonic_runtime"]` to the `protobuf_library` and
`@rules_dx//rust:tonic` to the `deps` of code that serves or calls it.

For compiler options or extra sources, add a `rust_proto_transform` to the
library's `data`.

## Quality

### Run one check

```sh
dx lint //hello:hello
```

`dx format` and `dx typecheck` work the same way. Turn a check off for one
target with the tag `no-format`, `no-lint` or `no-typecheck`.

Each target also declares `<name>.format`, `<name>.lint` and
`<name>.typecheck` (`<name>_bin.*` for `rust_fuzz_test` and `rust_bench`).
Those names are reserved.

### Warnings and unsafe code

Rustc warnings fail the build. Turn off one on a target with `rustc_flags`, such
as `rustc_flags = ["-Aunused_variables"]`. To let all warnings of a target pass,
set `rustc_flags = ["--warn=warnings"]`.

`dx lint` denies `unsafe` code. Set `allow_unsafe_code = True` on a target that
needs it, and put a `// SAFETY:` comment on each `unsafe` block. See
[Quality tools](../docs/cli/commands/quality-tools.md#rust) for the other rules.

## Files read at compile time

A macro that reads a file at compile time only sees `compile_data`.
`dx generate` adds the files of `include_str!`, `include_bytes!` and
`include!`, and the `askama` templates. Add other files yourself:

```python
compile_data = glob(["assets/**"]),
```

If that folder has its own `BUILD.bazel`, name its target instead of a `glob`.

`include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/prices.txt"))` works
too. In a test, `dx generate` adds this line:

```python
rustc_env = {"CARGO_MANIFEST_DIR": "$${pwd}/path/to/package"},
```

Add it yourself when the include is inside `macro_rules!`. A test with this line
cannot use `env!("CARGO_MANIFEST_DIR")` for anything else. Use a path relative
to the source file there: `include_str!("prices.txt")`.

A library or binary can keep `env!("CARGO_MANIFEST_DIR")` as a value only when
it is the package path, so `dx generate` adds this line:

```python
rustc_env = {"CARGO_MANIFEST_DIR": "path/to/package"},
```

### SQLx

`sqlx::query!` and `sqlx::query_as!` read the `.sqlx` folder from
`cargo sqlx prepare`, and run Cargo to find it:

```python
compile_data = glob([".sqlx/*.json"]) + [
    "Cargo.toml",
    "@rules_dx//rust:cargo_binary",
],
rustc_env = {"CARGO": "$(execpath @rules_dx//rust:cargo_binary)"},
```

For `sqlx::migrate!` and `#[sqlx::test]`, add the migrations target that
`dx generate` makes:

```python
compile_data = ["//migrations:sql"],
```

SQLite also needs a patch, because the `libsqlite3-sys` build script bakes in
its folder path. Save this as `libsqlite3-sys.patch` at the repository root
(line numbers are for 0.40.0):

```diff
--- a/build.rs
+++ b/build.rs
@@ -146,1 +146,1 @@
-                let dir = format!("{}/{lib_name}", env!("CARGO_MANIFEST_DIR"));
+                let dir = format!("{}/{lib_name}", env::var("CARGO_MANIFEST_DIR").unwrap());
```

```starlark
cargo.annotation(
    crate = "libsqlite3-sys",
    patch_args = ["-p1"],
    patches = ["//:libsqlite3-sys.patch"],
)
```

## Build scripts

`dx generate` writes a `rust_build_script` for each `build.rs`. The script can
read the files of its package, as under Cargo. In a Bazel build, it can only
write to `OUT_DIR`. Writing into the source folder fails with
`ReadOnlyFilesystem` or `Permission denied`, so write generated files to
`OUT_DIR`:

```rust
let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
```

A file outside the package goes in `data`. Export it with
`exports_files(["table.txt"])`, then add `data = ["//shared:table.txt"]` to the
`rust_build_script`. Cargo sees it at `../shared/table.txt`, Bazel at
`../_main/shared/table.txt`, so try both.

If the crate compiles without the script, delete the `rust_build_script` and its
name in each `deps`, and stop `dx generate` from writing them again:

```starlark
# gazelle:exclude build.rs
```

## Tests

Write unit tests in the file they test, in a `#[cfg(test)]` module. Put
integration tests in `tests/`, one crate per file, and code they share in
`tests/<name>/mod.rs`.

A `rust_test` without a `#[test]` or `#[bench]` function fails, as does a
`rust_wasm_bindgen_test` without a `#[wasm_bindgen_test]`. With
`use_libtest_harness = False`, your `main` decides. A file that starts with
`#![cfg(...)]` can compile to no tests; `dx generate` sets `allow_empty = True`
for it.

A test starts in the root of its runfiles, not in its package folder as under
Cargo. Read a test file through `CARGO_MANIFEST_DIR`, which is the package path:

```rust
let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/items.json"));
```

`dx generate` adds `data` to a `rust_test` and a `rust_bench` for the folders
`testdata`, `tests/data`, `tests/fixtures` and `tests/testdata`. Your own `data`
stays as written.

`dx generate` adds a unit `rust_test` when it sees tests. If only a macro or
derive outside `#[cfg(test)]` writes them, add the target yourself.

`dx generate` also writes these two attributes:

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

rust_test(
    name = "parser_test",
    srcs = ["src/lib.rs"],
    coverage_lib = ":parser",
)
```

- `cargo_binaries` gives the test `CARGO_BIN_EXE_<name>`, as `cargo test` does.
  From another folder, read the full path with `std::env::var`, not `env!`.
- `coverage_lib` is for a test that compiles a library's sources itself, so
  coverage counts them as production code.

## Debug symbols and SBOM

Every `rust_binary` has two extra targets, built only when you name them:

```sh
bazel build //pkg:app.debug_symbols
bazel build //pkg:app.sbom
```

- `<name>.debug_symbols`: the binary to ship plus its
  [debug symbols](../cc/README.md#debug-symbols). Compile with
  `rustc_flags = ["-Cdebuginfo=2", "-Cstrip=none"]`.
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

For nightly `#[bench]` functions, set `use_libtest_harness = True`, add a
[nightly toolchain](#another-rust-version) and build with
`--@rules_dx//rust:toolchain=nightly`.

`rust_fuzz_test` builds a libFuzzer binary for
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md). Add `libfuzzer-sys` to `Cargo.toml`:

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

```rust
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    my_app::parse(data);
});
```

## Toolchain

### Another Rust version

rules_dx brings a tested Rust version. To use another, name it in
`MODULE.bazel`: a release such as `1.98.0`, `beta/<date>` or `nightly/<date>`.

```starlark
rust = use_extension("@rules_dx//rust:extensions.bzl", "rust")
rust.toolchain(version = "1.98.0")
rust.toolchain(
    name = "nightly",
    version = "nightly/2026-12-01",
)
```

Give each extra version a `name`. Pick one for a build with
`--@rules_dx//rust:toolchain=<name>`, or make it the default with
`rust.use_toolchain(name = "nightly")`.

The bundled version builds for arm64 macOS and iOS with the flags below. A
version of your own does not get them, also when it has no `name` and so
replaces the bundled one. Without them, a large binary can fail to link with
`__eh_frame section too large`. With them, the backtrace of a panic can stop
early and lose every frame of your own code, `main` included. Panics still
unwind and can be caught. Add them if your binary hits the link error:

```starlark
rust.toolchain(
    extra_exec_rustc_flags = {"aarch64-apple-darwin": ["-Cforce-unwind-tables=no"]},
    extra_rustc_flags = {
        "aarch64-apple-darwin": ["-Cforce-unwind-tables=no"],
        "aarch64-apple-ios": ["-Cforce-unwind-tables=no"],
        "aarch64-apple-ios-sim": ["-Cforce-unwind-tables=no"],
    },
    version = "1.98.0",
)
```

### Compiler flags

For one target, set `rustc_flags`. For all of them, use `.bazelrc`:

```text
build --@rules_dx//rust:extra_rustc_flag=-Ctarget-cpu=x86-64-v3
build --@rules_dx//rust:lto=thin
```

| Setting                                   | What it sets                                                           |
| ----------------------------------------- | ---------------------------------------------------------------------- |
| `extra_rustc_flag`                        | A `rustc` flag for your code and its crates. Repeat for more.          |
| `extra_exec_rustc_flag`                   | The same for build scripts and other programs run during the build.    |
| `extra_rustc_env`, `extra_exec_rustc_env` | An environment variable for `rustc`, as `NAME=value`.                  |
| `per_crate_rustc_flag`                    | A flag for some crates, as `<path or label prefix>@<flag>`.            |
| `clippy_flag`                             | A Clippy flag.                                                         |
| `codegen_units`                           | How many parts `rustc` splits a crate into. `-1` leaves it to `rustc`. |
| `lto`                                     | `unspecified`, `manual`, `off`, `thin_local`, `thin` or `fat`.         |

To find files at run time, use `@rules_dx//rust:runfiles`.

### Edition

Targets use edition 2024. Set `edition = "2021"` to change it. `dx generate`
copies `edition` from `Cargo.toml`.

### Name, version and description

`env!("CARGO_PKG_NAME")`, which `clap` uses, is the target name. `dx generate`
copies `version` and the description from `Cargo.toml`; without them they are
`0.0.0` and empty. If the Cargo package name differs, set `CARGO_PKG_NAME` in
`rustc_env`.

```python
rust_binary(
    name = "tool",
    srcs = ["src/main.rs"],
    rustc_env = {"CARGO_PKG_DESCRIPTION": "A small tool"},
    version = "1.2.3",
)
```

### WebAssembly

`rust_binary` builds native output, or a WASI module with
`platforms = ["wasip1_wasm32"]`. `rust_wasm_bindgen_binary` builds a browser
module:

```python
load("@rules_dx//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_binary")

rust_wasm_bindgen_binary(
    name = "tool_web",
    srcs = ["main.rs"],
)
```

`dx coverage` runs Wasm and browser tests but reports no coverage for them.

### Native

On a libstdc++ platform, such as `@rules_dx//qt:qt_linux_x86_64`, crates build
without the static C++ runtime and binaries link LLVM libunwind. Build `<name>`
there; the `<name>_upstream` targets are incompatible.

A `cc_library` in `deps` or `link_deps` links statically. Keep Rustc sandboxed
(the default). Unsandboxed on Linux (`--spawn_strategy=local`, a local
fallback, or a Windows host building for Linux), the linker may pick the `.so`
and the binary fails with `cannot open shared object file`. Then set
`linkstatic = True` on those `cc_library` targets.

List the DLLs a Windows program needs in `runtime_dlls`, and linker options in
`linkopts`:

```python
load("@rules_dx//platforms:defs.bzl", "platform_select")
load("@rules_dx//rust:defs.bzl", "rust_binary")

rust_binary(
    name = "viewer",
    srcs = ["main.rs"],
    linkopts = platform_select({
        "android": ["-llog"],
        "windows": ["/STACK:4194304"],
        "default": [],
    }),
    runtime_dlls = platform_select({
        "windows": ["//third_party/codec:codec.dll"],
        "default": [],
    }),
)
```

Two DLLs with the same file name fail the build. `linkopts` on a library reach
every program that links it. A file named in `linkopts`, such as a linker
script, also goes in `additional_linker_inputs`:
`linkopts = ["-Wl,-T,$(execpath app.lds)"]`.

### Browser

`rust_wasm_bindgen_binary` emits `<name>.js`, `<name>_bg.wasm` and type
declarations into `bazel-bin/<package>/<name>_bindgen`. Export functions with
`#[wasm_bindgen]`; the crate also needs a `fn main() {}`. The `wasm_bindgen`
crate is added to `deps` unless a dependency already brings it. If your binary
then uses it directly, list `@rules_dx//rust:wasm_bindgen`.

The bindings are an ES module. Set `target` to `bundler`, `nodejs`,
`no-modules` or `deno` for something else, and pass extra options in
`bindgen_flags`.

Guard browser-only code with
`#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]`. `dx check` and
`dx lint` check a library for your machine and skip that code. Lint it with
`dx lint --hosts=web_wasm32 //your/package/...`. In a library, put the
dependency behind the same condition, or `dx check` calls it unused:

```starlark
rust_library(
    name = "page",
    srcs = ["page.rs"],
    deps = select({
        "@platforms//cpu:wasm32": ["@rules_dx//rust:wasm_bindgen"],
        "//conditions:default": [],
    }),
)
```

#### Use it in a web page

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

```html
<script type="module">
  import init, { greet } from "./tool_web.js";
  await init();
  document.body.textContent = greet("Ada");
</script>
```

`dx run //web:server` serves <http://127.0.0.1:8000> on your machine only.
Change the port with `port` or `-- --port 9000`. Serve other files by mapping
them in `assets`, such as `{"logo.svg": "images/logo.svg"}`.

#### Use it in Node.js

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

`greet.mjs` imports `./tool_node_bindgen/tool_node.js`. The first line tells
`dx generate` which target that is: the path from the workspace root, without
`.js`. Here the package is `nodeapp`.

#### Test it in a browser

Write `#[wasm_bindgen_test]` cases in a file with a `fn main`:

```python
load("@rules_dx//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_test")

rust_wasm_bindgen_test(
    name = "browser_test",
    srcs = ["tests/browser_test.rs"],
)
```

Set `crate = ":tool_web"` instead of `srcs` to test an existing browser binary.
Tests run in a Firefox that Bazel fetches, never remotely. A Linux host needs
GTK 3.

#### Your own wasm-bindgen version

If your `Cargo.lock` has another `wasm-bindgen` version than rules_dx, the build
says the schema versions differ. Use your own:

```toml
[dependencies]
wasm-bindgen = "=0.2.130"
wasm-bindgen-cli = "=0.2.130"
wasm-bindgen-test = "=0.3.80"
```

```starlark
cargo.annotation(
    crate = "wasm-bindgen-cli",
    gen_binaries = [
        "wasm-bindgen",
        "wasm-bindgen-test-runner",
    ],
)
```

```text
common --@rules_dx//rust:wasm_bindgen=@crates//wasm-bindgen
common --@rules_dx//rust:wasm_bindgen_cli=@crates//wasm-bindgen-cli__wasm-bindgen
common --@rules_dx//rust:wasm_bindgen_test=@crates//wasm-bindgen-test
common --@rules_dx//rust:wasm_bindgen_test_runner=@crates//wasm-bindgen-cli__wasm-bindgen-test-runner
```

### WASI

```sh
dx build --platform wasip1_wasm32 //pkg:tool
```

A `rust_test` with `platforms = ["wasip1_wasm32"]` runs under Wasmtime:

```python
rust_test(
    name = "tool_wasi_test",
    srcs = ["tests/tool_test.rs"],
    data = ["input.txt"],
    env = {"TOOL_INPUT": "$(rlocationpath input.txt)"},
    platforms = ["wasip1_wasm32"],
)
```

The guest sees only your `args`, `env`, `env_inherit` and `data`. Read a data
file at `/` plus its `$(rlocationpath)`:
`std::fs::read_to_string(format!("/{path}"))`. Write one test for WASI and one
for native; `coverage_lib` and `runtime_dlls` are errors on a WASI test.

To check a WASI binary from a native `rust_test`, put
`@rules_dx//rust:wasmtime` and the module in `data`, `@rules_dx//rust:wasi_run`
in `deps`, pass their `$(rootpath)` values in `env`, and call
`wasi_run::run(runtime, module, args, env, preopens)`.

## Platforms

### Target triples

`bazel_dep(name = "rules_dx")` brings the `wasm32-unknown-unknown` and
`wasm32-wasip1` toolchains. Browser and WASI builds need no toolchain tag in
your `MODULE.bazel`.
