# `dx sync`

Use `dx sync` to put the managed tools, env values and generated source in place, and to refresh your editor files.

dx selects them all in one Bazel build: tools land in `.cache/dx/bin`, generated source under `.cache/dx/setups/current/generated`. It upgrades nothing. It always writes, so run `dx status` first to see drift.

```sh
dx sync
dx sync //proto:api
dx sync --output json
```

## Usage

```text
dx sync [<label>] [-- bazel-options...]
```

## Flags

| Flag                             | What it does                               |
| -------------------------------- | ------------------------------------------ |
| `-o, --output text\|json`        | Choose the output format.                  |
| `--workspace <dir>`              | Use this workspace directory.              |
| `-q, --quiet`                    | Hide summaries.                            |
| `-v, --verbose`                  | Show more logs.                            |
| `--color auto\|always\|never`    | Set color output.                          |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

`--apply`, `--fail-on` and `--report` are usage errors. `dx sync` writes no reports.

## Scopes

With no scope, `dx sync` selects the whole repository: every codegen rule that `//...` matches, so not `manual` ones. It fails if a package does not load. One exact `//` or `@` label, such as `//proto:api`, selects that target and every codegen shard in its package that depends on it. A label names one Bazel target; a pattern such as `//proto/...` names many. A pattern, relative label, path, empty value, or second label is a usage error.

## What it does

Run `dx sync` after you edit a `.capnp`, `.fbs`, or OpenAPI spec that a codegen rule reads. A second run with nothing changed reports the setup is already selected and writes nothing. Managed state lives under `.cache/dx/`. After a new selection commits, `dx sync` prunes the setups it replaced, except generations a lease or a running process still holds through its working directory, executable, open files or mapped libraries. Processes dx may not read, such as another user's, are skipped. If one of your own processes cannot be read, nothing is pruned. Where it cannot observe processes at all, as on macOS and Windows, it keeps the current and the previous setup and prunes the rest. A prune failure prints one warning and does not change the exit code.

`dx sync` records its targets in `.cache/dx/sync.targets`. `dx build`, `dx test`, `dx coverage`, `dx run` and `dx check` run the sync again with those targets after they succeed; see [Build](build.md#keeping-cachedx-in-step).

`dx sync` refreshes `.cache/dx/ide/`: the TypeScript `lib` link, the Python interpreter and the locked packages of every dependency group, `cc/compile_commands.json` and the `cc/clangd` link for C and C++ targets, `go/gopackagesdriver` (`gopackagesdriver.cmd` on Windows) for Go targets, and for Rust targets `rust_analyzer/flycheck.exe`, `rust_analyzer/discover_bazel_rust_project.exe` and a `user_config.json` that makes flycheck run clippy. When a language uses eslint, it also links the plugins of the shipped config to `.cache/dx/config/eslint/node_modules`. Set `go.toolsEnvVars.GOPACKAGESDRIVER` to the Go wrapper. A failed refresh prints one `ide_refresh_failed` warning and keeps the exit code.

dx picks the languages from the rules of the targets in your repository. A file that no target lists adds no editor files, and neither does a folder with `# dx:exclude`. `dx sync` asks Bazel each time. The sync after another command asks again only when you add, remove or rename a file, or change a `BUILD`, `.bzl`, `MODULE.bazel` or `.bazelrc` file. When Bazel cannot read the targets, `dx sync` fails. After another command, dx prints a `sync_failed` warning instead. When you synced only some targets and Bazel cannot read another one, dx prints one `ide_refresh_failed` warning. In each case dx keeps the editor files it has.

The refresh runs when `MODULE.bazel`, a lockfile or an editor file changed, and first prints `dx: updating the editor files for <names>`. If a Python dependency group does not build on your platform, the other groups are still linked and the failed group keeps its earlier links. `dx build`, `dx test`, `dx coverage`, `dx run` and `dx check` do not try a failed refresh again until one of those files changes. Run `dx sync` to try again now, or `dx status` to see the failure.

## Bazel args

dx sets `--remote_download_outputs=toplevel`, and in a workspace with Rust also `--@rules_dx//config:clippy_output_diagnostics=true` and `--@rules_dx//config:rustc_output_diagnostics=true`. Pass `--remote_download_outputs=all` or `--remote_download_all` to download everything.

These args exit `2`: `--aspects`, `--output_groups`, `--remote_download_minimal`, `--remote_download_outputs=minimal`, `--build_event_binary_file`, `--test_arg`, and the startup options `--bazelrc`, `--home_rc`, `--nohome_rc`, `--system_rc`, `--nosystem_rc`, `--output_base`, `--output_user_root`, `--host_jvm_args`, and `--server_jvm_out`. Pass `--output_base` and `--output_user_root` with `--bazel-startup-option`.

## Output

Text starts with `Running sync for <roots>`, then one result line:

- Up to date: `dx sync: already selected setup <setup> <pair>`.
- Changed: `dx sync: selected setup <setup> <pair>`.

`--quiet` hides all lines.

JSON emits `command_started`, an `operation` event, a `selection` event, and `command_finished` with `actions`. Failures emit an `error` with a code such as `bazel_failed`, `no_capability`, or `managed_commit_failed`.

## Exit codes

| Code         | Meaning                                                                                                                                                   |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                                                  |
| `1`          | `no_capability`, `managed_commit_failed`, unreadable or invalid build events, a Bazel or `bazel query` that cannot start, or a Bazel stopped by a signal. |
| `2`          | Usage or scope error, a conflicting diagnostics flag, a rejected arg, or a failed `bazel query`.                                                          |
| `36`         | dx could not lock the [worktree slot](worktree.md) it runs in.                                                                                            |
| Bazel's code | Bazel failed.                                                                                                                                             |

## Codegen pairs

The plan admits these generator and language pairs: protobuf/rust, flatbuffers/cpp, flatbuffers/rust, flatbuffers/java, capnp/cpp, capnp/rust, capnp/java, thrift/cpp, thrift/rust, thrift/java, avro/cpp, avro/java, openapi/typescript, openapi/go, openapi/python, and openapi/rust.

Each library rule carries its own plan entries. Each generated file lands at `gen/` plus its schema path, or its file name for a rule that generates one file. A srcjar lands at `gen/` plus its library package and file name. Set `codegen_path` on the library to replace the `gen` directory. A `rust_proto_library` lands its `<protobuf_library name>.lib.rs` at `gen/` plus the protobuf_library package and takes no `codegen_path`. Select generated sources with `dx sync`. To encode or decode `rust_proto_library` messages, a crate depends on `@rules_dx//rust:prost`, and on `@rules_dx//rust:prost_types` for well-known types. `dx generate` adds these deps for `use prost::` and `use prost_types::`. A custom prost toolchain uses its own runtime crates and needs a `# gazelle:resolve rust prost <label>` line for each.

- gRPC for Rust needs no extra rule. `rust_proto_library` emits tonic stubs when the proto has a `service`. The default toolchain links only the prost runtime into each crate; a `protobuf_library` with a `service` lists `@rules_dx//rust:tonic_runtime` in `data` to link `@rules_dx//rust:tonic` and `tonic-prost` into its stubs. `dx generate` adds that entry when the project uses Cargo crates, keeps the other `data` entries, and drops the entry from a `protobuf_library` without a `service`. Depend on `@rules_dx//rust:tonic` and `@rules_dx//rust:tokio` to serve or call it. `dx generate` adds `@rules_dx//rust:tonic`, `@rules_dx//rust:tokio` and `@rules_dx//rust:tokio_stream` for code that uses `tonic`, `tokio` and `tokio_stream`, unless `Cargo.toml` lists the crate. A custom prost toolchain that sets `tonic_runtime` links it into every crate, and needs `tonic_plugin` with it.
- A Java library plans one srcjar per direct dep. A library plans the files of the libraries in its `deps` only.
- `capnproto_rust_library`, `thrift_rust_library` and `flatbuffers_rust_library` load from `@rules_dx//<lang>:rust.bzl`. They take `(name, library, crate_name = None, deps = [], codegen_path = None, **kwargs)`; `edition` or `rustc_flags` in `kwargs` replace the defaults. `deps` needs the Rust library of each dep of `library`, so a type that two schemas share is one Rust type. It may also have other crates. A thrift `uuid` field needs no dep. For thrift and flatbuffers, `dx generate` adds the Rust libraries that `library` needs, removes those it no longer needs, and keeps every other dep.
- `flatbuffers_cc_library` takes `gen_object_api = True` for the object API. `flatbuffers_rust_library` generates a module `<stem>_generated` for each schema and re-exports its types from the crate root. When two schemas of a library share a namespace, name the types through the module.
- Every schema for `capnproto_java_library` needs the `$Java.package` annotation from `/capnp/java.capnp`. A relative capnp import must stay in the schema's directory. Use an absolute `/pkg/file.capnp` import across packages. With [`strip_import_prefix`](quality-tools.md#capn-proto), the import path and the generated files start below that folder.
- `avro_cc_library` generates one header, `<package>/<name>.hh`, for each `avro_library`. The header includes the headers of the libraries in its `deps`, so a type two schemas import is one C++ type. Set the C++ namespace with `cc_namespace` on the `avro_library`. Keep each Avro type in one `.avsc` file or use an `.avdl`. Read Java classes with `SpecificDatumReader` using `-Dorg.apache.avro.SERIALIZABLE_PACKAGES=<your.package>`.
- `avro_java_library` runs with Avro 1.12.2 and its dependencies. To use the Avro of your own Maven lock, add `common --@rules_dx//avro:runtime_java=@maven//:org_apache_avro_avro` to `.bazelrc`. The generated classes need Avro 1.12.1 or newer.
- Avro has no Rust codegen.
- OpenAPI roots must be OpenAPI 3.0, 3.1, or 3.2. A remote `$ref` or an undeclared file `$ref` fails the build. `root` is required when the spec has several roots.
