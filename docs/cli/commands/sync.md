# `dx sync`

Use `dx sync` to put the managed tools and generated source in place and refresh your editor files.

```sh
dx sync
dx sync //proto:api
dx sync --output json
```

One Bazel build selects everything: tools land in `.cache/dx/bin`, generated source in `.cache/dx/setups/current/generated`. It upgrades nothing. It always writes, so run `dx status` first if you only want to see drift. Run it after you edit a `.capnp`, `.fbs` or OpenAPI spec.

## Usage

```text
dx sync [<label>] [-- bazel-options...]
```

## Flags

| Flag                                                                                   | What it does                            |
| -------------------------------------------------------------------------------------- | --------------------------------------- |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).  |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags). |

`--apply`, `--fail-on` and `--report` are usage errors. There are no reports.

## Scopes

With no scope, `dx sync` covers the codegen rules that `//...` matches (not `manual` ones). One exact label, such as `//proto:api`, selects that target and the codegen in its package that depends on it. Patterns, relative labels, paths and a second label are usage errors.

## What it refreshes

- `.cache/dx/ide/`: the TypeScript `lib` link, the Python interpreter and locked packages, C and C++ `compile_commands.json` and `clangd`, the Go packages driver (set `go.toolsEnvVars.GOPACKAGESDRIVER` to `go/gopackagesdriver`), and rust-analyzer with clippy on save.
- ESLint plugins of the shipped config, in `.cache/dx/config/eslint/node_modules`.
- The setup it replaced is pruned, unless something still uses it.

The languages come from the rules of your targets, so a file no target lists, or a folder with `# dx:exclude`, adds no editor files. If an editor refresh fails you get one `ide_refresh_failed` warning and keep the old files. Run `dx sync` to try again, or `dx status` to see the failure.

dx remembers what you synced in `.cache/dx/sync.targets` and syncs it again after `build`, `test`, `coverage`, `run` and `check`. See [Keeping `.cache/dx` in step](build.md#keeping-cachedx-in-step).

## Bazel args

dx sets `--remote_download_outputs=toplevel`, and the Rust diagnostics flags in a Rust workspace. Pass `--remote_download_all` to download everything.

These exit `2`: `--aspects`, `--output_groups`, `--remote_download_minimal`, `--remote_download_outputs=minimal`, `--build_event_binary_file`, `--test_arg`, and the startup options `--bazelrc`, `--home_rc`, `--nohome_rc`, `--system_rc`, `--nosystem_rc`, `--output_base`, `--output_user_root`, `--host_jvm_args` and `--server_jvm_out`. Use `--bazel-startup-option` for `--output_base` and `--output_user_root`.

## Output

Text prints `Running sync for <roots>`, then `dx sync: selected setup <setup> <pair>`, or `already selected` when nothing changed. `--quiet` hides both. JSON has an `operation` and a `selection` event, and an `error` such as `bazel_failed`, `no_capability` or `managed_commit_failed`.

## Exit codes

| Code         | Meaning                                                                                                                                                   |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                                                  |
| `1`          | `no_capability`, `managed_commit_failed`, unreadable or invalid build events, a Bazel or `bazel query` that cannot start, or a Bazel stopped by a signal. |
| `2`          | Usage or scope error, a conflicting diagnostics flag, a rejected arg, or a failed `bazel query`.                                                          |
| `36`         | dx could not lock the [worktree slot](worktree.md) it runs in.                                                                                            |
| Bazel's code | Bazel failed.                                                                                                                                             |

## Generated code

dx generates source for these pairs: protobuf/rust, flatbuffers/cpp, flatbuffers/rust, flatbuffers/java, capnp/cpp, capnp/rust, capnp/java, thrift/cpp, thrift/rust, thrift/java, avro/cpp, avro/java, openapi/typescript, openapi/go, openapi/python and openapi/rust.

Each generated file lands at `gen/` plus its schema path (or file name when a rule makes one file). Two kinds have their own directory, because their content differs between libraries of one schema: a Rust library of a thrift, capnp or flatbuffers schema lands at `gen/<package>/<name>_generated_<kind>_rs/`, with `thrift`, `capnp` or `fbs` as the kind, and a `flatbuffers_cc_library` with `gen_object_api = True` lands at `gen/object_api/`. Set `codegen_path` on the library to use another directory than `gen`. `rust_proto_library` lands `<name>.lib.rs` under the `protobuf_library` package and has no `codegen_path`.

### Rust protobuf and gRPC

- Depend on `@rules_dx//rust:prost` (and `:prost_types` for well-known types). `dx generate` adds these for `use prost::` and `use prost_types::`.
- A proto with a `service` gets tonic stubs. Depend on `@rules_dx//rust:tonic` and `:tokio` to serve or call it. `dx generate` adds these, and lists `@rules_dx//rust:tonic_runtime` in the `protobuf_library`'s `data` when you use Cargo crates.
- A custom prost toolchain uses its own runtime crates and needs a `# gazelle:resolve rust prost <label>` line for each. If it sets `tonic_runtime`, it needs `tonic_plugin` too.

### Other schema languages

- `capnproto_rust_library`, `thrift_rust_library` and `flatbuffers_rust_library` load from `@rules_dx//<lang>:rust.bzl` and take `(name, library, crate_name = None, deps = [], codegen_path = None, **kwargs)`. `deps` needs the Rust library of each dep of `library`, so shared types are one Rust type. `dx generate` maintains those for thrift and flatbuffers.
- `flatbuffers_cc_library` takes `gen_object_api = True`. `flatbuffers_rust_library` makes a `<stem>_generated` module per schema; if two schemas share a namespace, name types through the module.
- Java: a library plans one srcjar per direct dep. Every `capnproto_java_library` schema needs `$Java.package` from `/capnp/java.capnp`, and a relative capnp import must stay in the schema's directory. See also [`strip_import_prefix`](quality-tools.md#capn-proto).
- Avro: `avro_cc_library` makes `<package>/<name>.hh` per `avro_library`; set the namespace with `cc_namespace`, and keep each type in one `.avsc` or use `.avdl`. Read Java classes with `SpecificDatumReader` and `-Dorg.apache.avro.SERIALIZABLE_PACKAGES=<your.package>`. `avro_java_library` uses Avro 1.12.2; to use your own (1.12.1 or newer), add `common --@rules_dx//avro:runtime_java=@maven//:org_apache_avro_avro` to `.bazelrc`. Avro has no Rust codegen.
- OpenAPI roots must be 3.0, 3.1 or 3.2. A remote or undeclared `$ref` fails the build. `root` is required with several roots.
