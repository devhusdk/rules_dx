# Quality commands

Use `dx lint`, `dx typecheck` and `dx format` to find and fix code problems before review.

`dx lint` runs linters. `dx typecheck` runs type checkers and compilers in check mode. `dx format` checks formatting. Each reports what it finds and writes nothing until you pass `--apply`.

```sh
dx lint //...
dx lint --affected
dx lint --platforms=windows_x86_64,macos_arm64 //cli/...
dx lint --apply //cli/...
dx typecheck --fail-on error //cli/...
dx format --here
dx format --apply //cli/...
```

## Usage

```text
dx lint [--apply] [--diff] [--unsafe] [--online] [--platforms <host,...>] [--breaking-against[=REF]] [--here] [--affected [--since <ref>|--base <ref>] [--lint-scope direct|closure]] [scope ...] [-- bazel-options ...]
dx typecheck [--apply] [--diff] [--unsafe] [--here] [--affected [--since <ref>|--base <ref>]] [scope ...] [-- bazel-options ...]
dx format [--apply] [--diff] [--unsafe] [--here] [--affected [--since <ref>|--base <ref>]] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag | What it does |
| --- | --- |
| `--apply` | Write validated fixes. Text output prints `Applied: <path>` per file, then `Applied N file(s).` |
| `--unsafe` | With `--apply` or `--diff`, also include the fixes a tool marks unsafe (ruff unsafe fixes, clippy `MaybeIncorrect`). clippy applies its `MachineApplicable` suggestions with plain `--apply`. Without either, exit `2`. JSON `command_started` carries `"unsafe_fixes": true`. Other tools apply only their safe fixes. |
| `--breaking-against[=REF]` | `lint` only. Also run `buf breaking` against the merge base of `HEAD` and `REF` (default `origin/HEAD`). |
| `--online` | `lint` only. Check external links too. Needs network. |
| `--platforms <host,...>` | `lint` only. Lint the selected targets for each listed host from this host: `linux_x86_64`, `linux_arm64`, `macos_x86_64`, `macos_arm64`, `windows_x86_64` or `windows_arm64`. Repeatable; comma separated. `dx` runs one build per host with `--platforms=@rules_dx//tools/platforms:<host>` and reports the findings of all hosts together, with the usual policy filtering. A finding that every host reports prints once. It covers Rust (clippy), Go (the `nogo` analyzers) and C and C++ (clang-tidy and compiler diagnostics). Check only: with `--apply` or `--diff`, exit `2`. A host whose build fails makes the result incomplete and exits with Bazel's code. |
| `--diff` | Print the edits as a unified patch on stdout instead of findings, and write nothing. With `--apply`, print the patch of what was written. Cannot be combined with `--output json`. |
| `--fail-on info\|warning\|error` | Severity that fails the run. Default `warning`. |
| `--report sarif=<dest>` | Write a SARIF report. Repeatable. `lint` and `typecheck` only; `format` has no report. |
| `-o, --output text\|json` | Choose the output format. Default `text`, or `json` when a coding agent runs dx. |
| `--include-edits` | Add `source_digest` and full `edits` to JSON `change` events. Needs `--output json`, else exit `2`. |
| `--max-findings <n>` | Print at most `n` `diagnostic` events per tool in JSON output. Default `50`; `0` prints all. Needs `--output json`, else exit `2`. A `findings_truncated` notice says how many were left out, and `command_finished` carries `findings.omitted`, `findings.by_tool` and `findings.by_rule` with exact counts. |
| `--here` | Scope to the current directory tree. |
| `--affected` | Scope to targets your changes reach. A changed file no target uses selects nothing. `format` takes only the targets that read a changed file. `lint` adds the targets that depend on them directly. It adds every target that depends on them with `--lint-scope closure` or when a dependency version changes. With none, prints `no affected targets` and exits `0`. With `--diff`, the line goes to stderr and stdout stays empty. |
| `--since <ref>` | With `--affected`: diff from this ref instead of the merge-base. Without `--affected`, exit `2`. |
| `--base <ref>` | With `--affected`: take the merge-base with this branch instead of the default branch. Not with `--since`. Without `--affected`, exit `2`. |
| `--lint-scope direct\|closure` | `lint` only. With `--affected`: add the direct dependents (`direct`, the default) or every dependent (`closure`). Without `--affected`, exit `2`. |
| `--workspace <dir>` | Use this workspace dir. |
| `-q, --quiet` | Hide summaries. Findings and failures still print. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. Use it for `--output_base` and `--output_user_root`. |

## Scopes

No scope means `//...`, every target in the workspace. A Bazel target is one buildable unit, such as a library or a test. Pass Bazel labels such as `//cli:dx` or patterns such as `//cli/...`, or workspace-relative files and dirs. `--here` cannot be combined with explicit scopes or with `--affected`. `--affected` with scopes keeps only the affected targets inside them. When every scope is a file or directory, findings and fixes are limited to those paths; the rest of the owning target is checked but neither reported nor rewritten. A `clippy.toml` scope stands for its package. A file that a `.bazelrc` flag names, or one that reaches such a target, is checked through its owning targets only, and dx prints a `next:` line telling you to run `dx check --affected` to re-check everything that reads it. With `--output=json` the same message is an info `notice` with code `config_readers_unchecked`. `--apply` writes only to the given paths. A label or pattern among the scopes reports its whole target. With `--affected`, `--apply` writes only the changed files and the `BUILD` file of each one's package. A fix to any other file is refused as `outside_scope`. Targets that do not fit the target platform are skipped, even when named. See [Scope defaults](scope-defaults.md).

## Bazel options

Args after `--` go to Bazel. dx adds `--keep_going` and `--remote_download_outputs=toplevel` after them. Pass `--remote_download_outputs=all` or `--remote_download_all` to download all outputs.

These args exit `2`: `--aspects`, `--output_groups`, `--build_event_binary_file`, `--nokeep_going`, `--remote_download_minimal`, `--test_arg`, and the startup options `--bazelrc`, `--home_rc`, `--nohome_rc`, `--system_rc`, `--nosystem_rc`, `--output_base`, `--output_user_root`, `--host_jvm_args` and `--server_jvm_out`.

In a workspace with Rust, all three commands set `--@rules_dx//config:clippy_output_diagnostics=true` and `--@rules_dx//config:rustc_output_diagnostics=true`. Another value for either, or for the matching `@rules_rust//rust/settings` flag, exits `2`. Use the repo name your `MODULE.bazel` gives rules_dx. `dx lint` reports unused crate dependencies from its own clippy run, without changing the Bazel configuration.

`.dx/bazelrc` also sets these flags:

- Every workspace: `--check_direct_dependencies=error`, so a `MODULE.bazel` that asks for an older version than the build resolves fails. `--incompatible_exclude_starlark_flags_from_exec_config` keeps target-only settings out of tool builds. On Linux, `--linkopt` and `--host_linkopt` get `-Wno-unused-command-line-argument`. On Linux and macOS, `--sandbox_default_allow_network=false` cuts the network from sandboxed actions; tag a target that needs it `requires-network`.
- Rust: `--@rules_dx//config:extra_rustc_flags=--deny=warnings` and `--@rules_dx//config:extra_exec_rustc_flags=--deny=warnings` make rustc warnings errors, for exec tools too. On Linux, macOS and Windows, `--@rules_dx//config:pipelined_compilation=true` turns on pipelining. `--@rules_dx//config:transitive_srcs_in_inputs=true` adds the sources of dependencies to rustc inputs, so sandboxed, remote and local builds give the same crate.
- Python: tests run with `PYTHONWARNINGS=error`.
- Java: `--javacopt=-Xlint:all` and `--experimental_strict_java_deps=error`.

To change one, set the flag again in `.bazelrc` after the `.dx/bazelrc` import.

## Output

Text prints one line per finding:

```text
path:line:column: severity: message [tool/rule]
```

Lines and columns count Unicode characters. A finding without a position prints `path:`. A finding without a file prints `(no file):`. Identical findings print once with `(xN)`. Text ends with a summary on stderr, such as `2 error(s), 5 warning(s) in 4 file(s), 3 fixable with --apply`, or `no findings in N target(s)` when clean, where N counts the targets a tool reported on, followed by a `dx: <total> actions, ...` line. With color on, the severity word is red for errors and yellow for warnings.

When files need changes, text prints `N file(s) need changes. Apply them with: dx <command> --apply ...`. Failures print a `next:` line with the fix.

`--diff` prints the patch on stdout. `Not applied:` and `Conflict:` lines go to stderr.

JSON prints one `change` per file with `path`, `kind`, `edit_count` and `effect` (`proposed`, `applied` or `refused`). A refused change has a `reason`: `stale_source`, `unreadable_source`, `invalid_edits`, `write_failed`, `incomplete_collection`, `conflicting_digests`, `conflicting_candidates`, `outside_scope` or `outside_workspace`. A fix to a linked file is written to the file the link points to; `outside_workspace` means the link points outside the workspace, so the fix is not written. A check with proposed changes adds an info `notice` with code `changes_proposed`; its `message` is the `--apply` command. A tool that was skipped on this host adds a warning `notice` with code `tool_skipped`; its `message` names the tool and the reason, as the text-mode `dx: note:` line does. Findings from several targets print once with a `count` and every target in `origins`.

A stdout SARIF report (`--report sarif=-`) works only with text output and moves findings to stderr. Relative destinations anchor at the workspace root. Colliding destinations and missing parent dirs exit `2`.

Failures:

- `dx: incomplete_results: <reason>` (JSON: an `incomplete_results` error) means a target failed, a result was invalid, or the build events ended early. Fixes are never applied.
- `dx: not_converged: <target> ... did not converge: OSCILLATION|ITERATION_LIMIT` means a target's fixes oscillated or hit the ten-round limit. That target proposes no fixes.
- A failed build reports `bazel_failed` for compile errors, or `analysis_failed`, with a `build_failure` event or a `dx: build failure:` line.

Several targets that fix the same file apply identical fixes once. Fixes that disagree leave the file unchanged and print a `Conflict:` line.

`--apply` removes unused `deps` entries and adds missing direct deps in one write per BUILD file. Missing deps are added only for main-repo labels; a finding for an external repository stays reported.

With `--platforms`, a finding's JSON `origins` list the Bazel configuration of each host that reported it.

`dx lint` without `--apply` also fails with `build_output_in_change` and exit `1` when the change adds build output or a file over 1 MiB, as [`dx check`](check.md#build-output-check) does. When `git` fails in that check, it exits `2` with `build_output_git_failed`.

### Severities and rule IDs

A finding is `info`, `warning` or `error`. `--fail-on` fails the run when any finding is at or above the given severity: `info` fails on everything, `warning` (default) on warnings and errors, `error` only on errors.

The text `[tool/rule]` suffix is the tool name and its rule code, for example `ruff/F401`. JSON diagnostics carry them as separate `tool` and `rule` fields.

### Silence one finding

dx has no suppression of its own. Use the tool's native inline form:

| Tool | Form |
| --- | --- |
| ruff | `# noqa: <code>` |
| clippy | `#[expect(clippy::<lint>, reason = "...")]`; `#[allow]` is denied |
| biome | `// biome-ignore <rule>: <reason>` |
| staticcheck | `//lint:ignore <check> <reason>` |
| shellcheck | `# shellcheck disable=SC<n>` |

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Findings at or above `--fail-on`; any proposed change in a check; an incomplete result set; a target that did not converge; a conflicting or unapplied fix; a failed report write; build output or a large file in the change (`lint` without `--apply`). |
| `2` | Usage or scope error, or `git` failed in the build output check. A file no target uses is not an error: it selects nothing and prints `no affected targets`. |
| Bazel's code | Bazel failed. |
| `128`+N | A signal stopped dx. |

## Environment

`NO_COLOR` and `BUILD_WORKSPACE_DIRECTORY` work as in every command; see [Environment](README.md#environment).

## Choose tools

Pick the tools in `dx.toml` at the workspace root. dx writes
`.dx/BUILD.bazel` from it, with the workspace policy and a config target for
each root tool config. Never edit `.dx/`; it is generated.

```toml
schema_version = 1

[families.toml]
lint = ["taplo", "typos"]
format = ["taplo"]
typecheck = []

[families.go]
disabled = true

[scope]
exclude = ["//third_party/..."]
```

`[families.<id>]` replaces the tools of one
capability (`lint`, `format`, `typecheck`, `audit`); a capability left out
keeps the default tools. `disabled = true` turns the family off. `[scope]
exclude` lists Bazel label patterns dx leaves out. Without `dx.toml`, every
family found in the tree runs the default tools. See the
[config reference](config.md#dxtoml) for every key.

TOML files are formatted and linted by `tombi`. To use `taplo` instead, set
`format = ["taplo"]` and `lint = ["taplo", "typos"]` under `[families.toml]`,
as in the example above.

To add or drop a tool without losing the defaults, start each entry with `+`
or `-`: `lint = ["+yamllint", "-typos"]`. `format = []` turns formatting off for
the family. `skip_tools = ["typos"]` drops a tool from every family. A disabled
family is left out of `dx lint`, `dx typecheck`, `dx format` and `dx check`.
Changes apply on the next run.

To change a rule, edit the tool's root config file. See
[Tool config files](#tool-config-files).

### Default tools

[Quality configs](../../quality-configs.md#default-tools) lists the format, lint and typecheck tools each family runs by default. Families outside that table are opt-in.

## Tools

The `Not on` column lists platforms where the tool does not run. Empty means all five: `linux_x86_64`, `linux_arm64`, `macos_arm64`, `windows_x86_64`, `windows_arm64`. The [support matrix](../../support-matrix.md) lists each language's platforms.

### Override a tool

Every tool runs from a managed executable. To use your own build, wrap it in a `dx_quality_tool` and pass that target after `--`. The tool ID stays the same, so findings read the same.

```starlark
# tools/BUILD.bazel
load("@rules_dx//core:defs.bzl", "dx_quality_tool")

dx_quality_tool(
    name = "my_tool",
    binary = ":my_tool_bin",
)
```

```sh
dx lint -- --@rules_dx//config:tool_<name>=//tools:my_tool
```

A flag that names any other target fails analysis and says how to wrap it.

An override applies to the targets dx checks. Tools that a build runs on the execution platform, such as code generators, are built with the pinned default, so an override does not rebuild them.

rules_dx ships ready-made wrappers. `@rules_dx//config:tool_<name>_default` is each flag's default. For `dart`, `julia_format`, `perltidy`, `qmlformat`, `swift_format`, `swift_lint`, `zig_ast_check` and `zig_fmt`, `@rules_dx//config:tool_<name>_fallback` is the rules_dx build of the tool.

Every tool in the tables below has an override flag named `tool_<id>`, except `clang_syntax`, `clang_tidy`, `clippy`, `csc`, `elixirc`, `erlc`, `flang`, `fsc`, `ghc`, `javac`, `kotlinc`, `ldc`, `nvcc_syntax`, `ocaml`, `roslyn`, `rustc`, `rustfmt`, `scalac`, `swiftc`, `tsc` and `zig`. `avro_tools` uses `tool_avro`, and `trivy_config` and `trivy_image_config` share `tool_trivy`.

The `actionlint`, `ruff`, `terraform`, `hadolint`, `opa`, `regal`, `ormolu` and `nixfmt` binaries must be a single executable file. The others must be executable targets. Anything else fails analysis with the tool named.

### Native languages

| Tool | Checks | Not on |
| --- | --- | --- |
| `clang_format` | Format C, C++, CUDA, Objective-C | |
| `clang_tidy` | Lint C, C++, CUDA, Objective-C | Objective-C: not on Linux or Windows |
| `clang_syntax` | Typecheck C, C++, Objective-C with `-fsyntax-only` | Objective-C: not on Linux or Windows |
| `nvcc_syntax` | Typecheck CUDA with `nvcc -cuda` | |
| `rustfmt` | Format Rust | |
| `clippy` | Lint Rust | |
| `rustc` | Typecheck Rust with `--emit=metadata`, without linking test or binary crates | |
| `gofumpt` | Format Go | |
| `govet`, `staticcheck`, `errcheck` | Lint Go | |
| `gotype` | Typecheck Go | |
| `modfmt` | Format `go.mod` (family `go_module`, from `go_module_srcs`) | |
| `zig_fmt` | Format Zig | |
| `zig_ast_check` | Lint Zig | |
| `zig` | Typecheck Zig | |
| `dscanner` | Lint D | |
| `ldc` | Typecheck D | |
| `fortitude` | Lint Fortran | |
| `flang` | Typecheck Fortran (opt-in) | |
| `swift_format` | Format Swift | |
| `swift_lint` | Lint Swift | |
| `swiftc` | Typecheck Swift (opt-in) | |

`clang_syntax` replays each compile action with `-fsyntax-only`, using the command line Bazel configured. A library with no compile action (header-only) has each workspace header parsed on its own, like `parse_headers` (`.h` as C, `.hh`, `.hpp` and `.hxx` as C++); other libraries check headers only through their compile actions (`--features=parse_headers` adds one per header). Toolchains without a readable command line (clang-cl, params files) fail with an explicit error. Select it with `typecheck = ["clang_syntax"]` on the `cc` family. It is the default typecheck of the `objc` family. It has no fix support.

`nvcc_syntax` replays each `CudaCompile` action with `-c` changed to `-cuda`. Device compilation still runs for every `-gencode` architecture, so the check is heavy. Select it with `typecheck = ["nvcc_syntax"]` on the `cuda` family. Params files and header-only `cuda_library` targets fail with an explicit error.

`clang_tidy` on a header-only `cuda_library` checks each workspace `.cuh` header on its own in CUDA mode.

`clang_tidy` on MSVC toolchains runs in clang-cl mode and names flags it cannot model: `/Yc`, `/Yu`, `/clr`, `/ZW`.

`clang_tidy` runs on the shipped config unless a `clang_tidy_config` is bound.

`clang_tidy` drops warnings located in an external repository's header or a generated header under `bazel-out/`. clang-tidy shows these because a note points at your code, but you cannot fix them there. A compile error in such a header still fails the check.

The shipped clang-tidy config is `core/quality/configs/clang_tidy/config.clang-tidy`. It sets `WarningsAsErrors: '*'` and lists 480 single checks from the `android-cloexec`, `bugprone`, `cert`, `clang-analyzer`, `concurrency`, `cppcoreguidelines`, `misc`, `modernize`, `openmp`, `performance`, `portability` and `readability` families and five `google` checks. It leaves out style-only checks, such as `readability-identifier-length`, `readability-identifier-naming` and `modernize-use-auto`, and checks that depend on project input: `android-cloexec-fopen`, `bugprone-throwing-static-initialization`, `cert-err58-cpp`, `clang-analyzer-security.insecureAPI.DeprecatedOrUnsafeBufferHandling`, `concurrency-mt-unsafe`, `cppcoreguidelines-owning-memory`, `cppcoreguidelines-pro-bounds-pointer-arithmetic` and `modernize-use-trailing-return-type`. A clang-tidy upgrade adds no checks until they are listed. It also sets `misc-include-cleaner.IgnoreHeaders` to `(.*/)?_[A-Za-z0-9_]+\.h`, so a symbol that an SDK declares in a private underscore header, such as macOS `_stdlib.h` behind `stdlib.h`, is satisfied by the public header the source includes. clang-tidy cannot extend a file at another path, so the config is used as a full copy: bind it with `clang_tidy_config`, and copy it to the root `.clang-tidy` for clangd.

`phpstan` takes its config from `core/quality/configs/phpstan/config.neon`. It sets no level and registers every rule and check parameter of levels 0 to max and of `phpstan-strict-rules` and `phpstan-deprecation-rules` one by one, so a PHPStan upgrade adds no check. It leaves out `disallowedShortTernary` and the checks PHPStan only enables in bleeding edge. Add a rule with a `services` entry tagged `phpstan.rules.rule`.

`clippy` takes its config from `core/quality/configs/clippy/`. It runs `clippy::all` and `pedantic` as warnings, which `-Dwarnings` turns into errors, plus these listed `restriction` and `nursery` lints: `as_pointer_underscore`, `as_ptr_cast_mut`, `as_underscore`, `assertions_on_result_states`, `branches_sharing_code`, `cfg_not_test`, `clear_with_drain`, `clone_on_ref_ptr`, `coerce_container_to_any`, `collection_is_never_read`, `debug_assert_with_mut_call`, `default_union_representation`, `deref_by_slicing`, `derive_partial_eq_without_eq`, `disallowed_script_idents`, `doc_link_code`, `empty_drop`, `empty_enum_variants_with_brackets`, `empty_enums`, `empty_structs_with_brackets`, `equatable_if_let`, `float_cmp_const`, `fn_to_numeric_cast_any`, `future_not_send`, `if_then_some_else_none`, `imprecise_flops`, `iter_on_empty_collections`, `iter_on_single_items`, `iter_with_drain`, `large_include_file`, `large_stack_frames`, `lossy_float_literal`, `map_with_unused_argument_over_ranges`, `missing_asserts_for_indexing`, `mixed_read_write_in_expression`, `mutex_atomic`, `mutex_integer`, `needless_collect`, `needless_pass_by_ref_mut`, `needless_raw_strings`, `needless_type_cast`, `non_send_fields_in_send_ty`, `non_zero_suggestions`, `or_fun_call`, `partial_pub_fields`, `path_buf_push_overwrite`, `pathbuf_init_then_push`, `pointer_format`, `precedence_bits`, `rc_buffer`, `read_zero_byte_vec`, `redundant_clone`, `redundant_test_prefix`, `redundant_type_annotations`, `renamed_function_params`, `rest_pat_in_fully_bound_structs`, `return_and_then`, `same_name_method`, `search_is_some`, `set_contains_or_insert`, `shadow_unrelated`, `significant_drop_in_scrutinee`, `single_option_map`, `str_to_string`, `string_lit_as_bytes`, `string_lit_chars_any`, `suboptimal_flops`, `suspicious_xor_used_as_pow`, `too_long_first_doc_paragraph`, `trailing_empty_array`, `trait_duplication_in_bounds`, `transmute_undefined_repr`, `trivial_regex`, `tuple_array_conversions`, `type_repetition_in_bounds`, `uninhabited_references`, `unnecessary_rest_pattern`, `unnecessary_safety_comment`, `unnecessary_self_imports`, `unnecessary_struct_initialization`, `unneeded_field_pattern`, `unused_peekable`, `unused_rounding`, `unused_trait_names`, `use_self`, `useless_let_if_seq`, `verbose_file_reads`, `volatile_composites`, `while_float`, `dbg_macro`. It denies `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, `unimplemented`, `exit`, `indexing_slicing`, `unwrap_in_result`, `panic_in_result_fn`, `get_unwrap`, `string_slice`, `fallible_impl_from`, `let_underscore_must_use`, `let_underscore_untyped`, `undocumented_unsafe_blocks`, `allow_attributes_without_reason`, `allow_attributes`, `match_wildcard_for_single_variants`, `let_underscore_future`, `unchecked_time_subtraction`, `large_futures`, `try_err`, `infinite_loop`, `cast_possible_truncation`, `cast_possible_wrap`, `cast_sign_loss`, `mem_forget`, `rc_mutex`, `multiple_unsafe_ops_per_block`, `string_add`, `create_dir`, `iter_over_hash_type`, `map_err_ignore`, `unused_result_ok`, `unsafe_code`, `unsafe_op_in_unsafe_fn`, `unused_must_use`, `missing_docs`, `unused_results`. It also warns on the rustc lints `rust_2018_idioms`, `unused_qualifications`, `unreachable_pub`, `missing_debug_implementations`, `missing_copy_implementations`, `trivial_casts`, `trivial_numeric_casts`, `unused_import_braces`, `unused_lifetimes`, `unit_bindings`, `single_use_lifetimes`, `variant_size_differences`, `non_ascii_idents`, `meta_variable_misuse`, `let_underscore_drop`, `explicit_outlives_requirements`, `keyword_idents`, `unused_macro_rules`, `unused_extern_crates`, `unnameable_types`, `redundant_lifetimes`, `redundant_imports`, `ffi_unwind_calls`, `impl_trait_redundant_captures`, `macro_use_extern_crate`, `missing_unsafe_on_extern`, `unsafe_attr_outside_unsafe`, `elided_lifetimes_in_paths`, `deref_into_dyn_supertrait`, `closure_returning_async_block`. It allows the clippy lints `missing_errors_doc`, `missing_panics_doc`, `struct_excessive_bools`, `too_many_lines`, `unnecessary_wraps`. `rust_test` and `testonly` crates skip `unwrap_used`, `expect_used`, `panic`, `unreachable`, `exit`, `indexing_slicing`, `unwrap_in_result`, `panic_in_result_fn`, `get_unwrap` and `string_slice`. Mark a needed exception with `#[expect(<lint>, reason = "...")]` on the item. When the workspace root has a `clippy.toml` or `.clippy.toml`, `.dx/bazelrc` points `@rules_dx//config:clippy_toml` at it, so its settings apply to every crate.

Set `allow_unsafe_code = True` on a `rust_library`, `rust_binary`, `rust_test`, `rust_proc_macro`, `rust_shared_library`, `rust_static_library` or `rust_build_script` to let that crate use `unsafe` code. Clippy still requires a `// SAFETY:` comment on each `unsafe` block. Setting both `allow_unsafe_code` and `lint_config` is an error.

`swift_format` and `swift_lint` enable every `swift-format` rule.

`zig_ast_check` also fails on these patterns. Comments and strings never match.

| Rule | Pattern |
| --- | --- |
| `catch_unreachable` | `catch unreachable` or `catch { unreachable; }` |
| `empty_catch` | `catch {}` |
| `debug_print` | `std.debug.print` outside a `test` block, also as `@import("std").debug.print` or through a `const` alias of `std` or `std.debug` |
| `todo_panic` | `@panic("TODO...")` |
| `unsafe_cast` | `@ptrCast`, `@alignCast` or `@intCast` without a `// SAFETY:` comment in the statement or in the comment lines right above it. A struct init or `switch` body counts as part of the statement that holds it |

`zig`, `zig_ast_check` and `zig_fmt` report every finding as an error.

The shipped `hadolint` config turns off inline ignores, so a `# hadolint ignore=` comment does not silence a finding. `hadolint` also fails on these patterns, each as an error.

| Rule | Pattern |
| --- | --- |
| `guard/reasonless_ignore` | `# hadolint ignore=` or `# hadolint global ignore=` with no reason. Add one after the rule list: `# hadolint ignore=DL3008 # apt pins drift weekly`. This matters when your own config allows inline ignores |
| `guard/unpinned_image` | `FROM` an image without an `@sha256:` digest. `scratch` and earlier build stages pass, and `ARG` defaults declared before the first `FROM` are expanded first |
| `guard/tls_off` | A `curl` or `wget` call in `RUN` that turns off certificate checks with curl's insecure option or wget's no-check-certificate option |

The Kubernetes lint (`kubeconform`, `helm` and `trivy_config` on manifests and charts) runs only when the scope holds a `Chart.yaml` or a YAML file with top-level `apiVersion` and `kind` keys. Other YAML and JSON files get only the YAML and JSON tools, such as `yamllint`. `kubeconform` runs with `-strict`, so duplicate keys fail. `kubernetes_schemas` carries only the schemas and `skip_kinds`.

`sqlfluff` takes its config from `core/quality/configs/sqlfluff/`. It lists 49 rules instead of `all`: `AL01`, `AL02`, `AL03`, `AL04`, `AL05`, `AL07`, `AL08`, `AL09`, `AL10`, `AM01`, `AM03`, `AM04`, `AM05`, `AM06`, `AM07`, `AM08`, `AM09`, `CV02`, `CV04`, `CV05`, `CV06`, `CV07`, `CV08`, `CV11`, `CV12`, `OR01`, `PG01`, `PG02`, `RF01`, `RF02`, `RF03`, `RF04`, `RF05`, `RF06`, `RF07`, `ST01`, `ST02`, `ST03`, `ST04`, `ST05`, `ST06`, `ST07`, `ST09`, `ST10`, `ST11`, `ST12`, `TQ01`, `TQ02`, `TQ03`. `AL07`, `PG01`, `PG02` and `RF07` are switched on with `force_enable`. It leaves out `AL06`, `CV09`, `CV10`, `CV13` and `TQ04`. The layout (`LT*`) and capitalisation (`CP*`) rules, `AM02`, `CV01`, `CV03`, `ST08` and `JJ01` are checked by `dx format`, not `dx lint`. `dx format --apply` cannot fix some of them, such as `LT05`, so they stay reported. Inline `noqa` comments are ignored.

`julialint` takes its config from `core/quality/configs/julialint/`. It names 33 rules and sets no preset: `async_task`, `bare_using`, `break_continue`, `config_errors`, `const_decl`, `const_if_condition`, `debug_statement`, `detached_docstring`, `duplicate_branch_condition`, `duplicate_function_argument`, `environment_errors`, `global_const_decl`, `include_errors`, `incorrect_call_args`, `incorrect_iter_spec`, `index_from_length`, `invalid_type_declaration`, `kw_default_mismatch`, `literal_use`, `module_name`, `nan_comparison`, `nothing_comparison`, `pointless_boolean`, `shadowed_config`, `string_concat_style`, `syntax_errors`, `syntax_warnings`, `testitem_errors`, `toml_syntax_errors`, `type_piracy`, `unused_binding`, `unused_function_argument`, `unused_type_parameter`. `config_errors`, `syntax_errors`, `testitem_errors` and `toml_syntax_errors` are errors; the rest are warnings. It leaves out `computed_include`, `missing_reference`, `relative_import` and `unresolved_import`.

`ansible_lint` takes its config from `core/quality/configs/ansible_lint/`. It sets no profile and runs in strict mode with an empty `warn_list`. It checks these 94 tags: `args[module]`, `avoid-implicit`, `command-instead-of-module`, `command-instead-of-shell`, `complexity`, `deprecated-bare-vars`, `deprecated-local-action`, `deprecated-module`, `empty-string-compare`, `fqcn[action-core]`, `fqcn[action]`, `fqcn[canonical]`, `fqcn[deep]`, `fqcn[keyword]`, `galaxy-version-incorrect`, `galaxy[invalid-dependency-version]`, `galaxy[no-changelog]`, `galaxy[no-license]`, `galaxy[no-repository]`, `galaxy[no-runtime]`, `galaxy[tags-count]`, `galaxy[tags-format]`, `galaxy[tags-length]`, `galaxy[tags]`, `galaxy[version-missing]`, `ignore-errors`, `inline-env-var`, `internal-error`, `jinja[invalid]`, `key-order[task]`, `latest[git]`, `latest[hg]`, `literal-compare`, `load-failure`, `meta-incorrect`, `meta-no-tags`, `meta-runtime[invalid-version]`, `meta-runtime[unsupported-version]`, `name[casing]`, `name[missing]`, `name[play]`, `name[prefix]`, `name[template]`, `name[unique]`, `no-changed-when`, `no-free-form`, `no-free-form[raw-non-string]`, `no-free-form[raw]`, `no-handler`, `no-jinja-when`, `no-log-password`, `no-prompting`, `no-relative-paths`, `no-same-owner`, `package-latest`, `parser-error`, `partial-become`, `risky-file-permissions`, `risky-octal`, `risky-shell-pipe`, `role-name`, `role-name[path]`, `sanity[bad-ignore]`, `sanity[cannot-ignore]`, `schema`, `schema[ansible-lint-config]`, `schema[ansible-navigator-config]`, `schema[changelog]`, `schema[execution-environment]`, `schema[galaxy]`, `schema[inventory]`, `schema[meta-runtime]`, `schema[meta]`, `schema[molecule]`, `schema[moves]`, `schema[play-argspec]`, `schema[playbook]`, `schema[requirements]`, `schema[role-arg-spec]`, `schema[rulebook]`, `schema[tasks]`, `schema[vars]`, `var-naming[no-jinja]`, `var-naming[no-keyword]`, `var-naming[no-reserved]`, `var-naming[no-role-prefix]`, `var-naming[non-ascii]`, `var-naming[non-string]`, `var-naming[pattern]`, `var-naming[read-only]`, `warning`, `yaml[key-duplicates]`, `yaml[octal-values]` and `yaml[truthy]`. The bare `schema` tag keeps every `schema[...]` finding. `syntax-check` always runs. The opt-in rules `empty-string-compare`, `galaxy-version-incorrect`, `no-log-password`, `no-prompting` and `no-same-owner`, and `name[prefix]`, are switched on in `enable_list`. It leaves out `no-tabs`, `jinja[spacing]`, the `yaml` tags other than `yaml[key-duplicates]`, `yaml[octal-values]` and `yaml[truthy]`, `playbook-extension` and `meta-video-links`.

`tflint` takes its config from `core/quality/configs/tflint/`. It turns on `terraform_deprecated_index`, `terraform_deprecated_interpolation`, `terraform_deprecated_lookup`, `terraform_documented_outputs`, `terraform_documented_variables`, `terraform_empty_list_equality`, `terraform_json_syntax`, `terraform_map_duplicate_keys`, `terraform_module_pinned_source`, `terraform_module_shallow_clone`, `terraform_module_version`, `terraform_required_providers`, `terraform_required_version`, `terraform_standard_module_structure`, `terraform_typed_variables`, `terraform_unused_declarations`, `terraform_unused_required_providers` and `terraform_workspace_remote` from the bundled `terraform` ruleset; `terraform_module_version` requires an exact version.

`cfn_lint` takes its config from `core/quality/configs/cfn_lint/`. It runs every error and warning rule and adds 17 informational rules: `I1002`, `I1003`, `I2003`, `I2010`, `I2011`, `I3010`, `I3011`, `I3012`, `I3013`, `I3037`, `I3042`, `I3100`, `I3510`, `I6010`, `I6011`, `I7002` and `I7010`.

`redocly` takes its config from `core/quality/configs/redocly/`. It lists 51 rules, none from a ruleset such as `all`: `component-name-unique`, `no-ambiguous-paths`, `no-channel-trailing-slash`, `no-duplicated-enum-values`, `no-duplicated-tag-names`, `no-empty-servers`, `no-enum-type-mismatch`, `no-example-value-and-externalValue`, `no-http-verbs-in-paths`, `no-identical-paths`, `no-illogical-composition-keywords`, `no-invalid-media-type-examples`, `no-invalid-parameter-examples`, `no-invalid-schema-examples`, `no-mixed-number-range-constraints`, `no-path-trailing-slash`, `no-required-schema-properties-undefined`, `no-schema-type-mismatch`, `no-server-example.com`, `no-server-trailing-slash`, `no-server-variables-empty-enum`, `no-undefined-server-variable`, `no-unresolved-refs`, `no-unsafe-markdown`, `no-unused-components`, `nullable-type-sibling`, `operation-2xx-response`, `operation-4xx-response`, `operation-operationId`, `operation-operationId-unique`, `operation-operationId-url-safe`, `operation-parameters-unique`, `operation-summary`, `operation-tag-defined`, `parameter-description`, `path-declaration-must-exist`, `path-not-include-query`, `path-parameters-defined`, `path-params-defined`, `response-mime-type`, `security-defined`, `security-scopes-defined`, `spec-components-invalid-map-name`, `spec-discriminator-defaultMapping`, `spec-example-values`, `spec-no-invalid-encoding-combinations`, `spec-no-invalid-tag-parents`, `spec-querystring-parameters`, `spec-ref-siblings`, `spec-strict-refs`, `struct`. `response-mime-type` allows only `application/json` and `application/problem+json`. It leaves out `array-parameter-serialization`, `boolean-parameter-prefixes`, `channels-kebab-case`, `info-contact`, `info-license`, `info-license-strict`, `operation-4xx-problem-details-rfc7807`, `operation-description`, `operation-singular-tag`, `path-http-verbs-order`, `path-segment-plural`, `paths-kebab-case`, `request-mime-type`, `required-string-property-missing-min-length`, `response-contains-header`, `response-contains-property`, `scalar-property-missing-example`, `tag-description` and `tags-alphabetical`. It sets no Arazzo, Overlay, OpenRPC or GraphQL rules.

`buildifier` takes its config from `core/quality/configs/buildifier/`. It lints with an explicit list of 93 warnings, not `all`: `attr-applicable_licenses`, `attr-cfg`, `attr-license`, `attr-licenses`, `attr-non-empty`, `attr-output-default`, `attr-single-file`, `build-args-kwargs`, `bzl-visibility`, `confusing-name`, `constant-glob`, `ctx-actions`, `ctx-args`, `deprecated-function`, `depset-items`, `depset-iteration`, `depset-union`, `dict-concatenation`, `dict-method-named-arg`, `duplicated-name`, `filetype`, `function-docstring`, `function-docstring-header`, `git-repository`, `http-archive`, `integer-division`, `keyword-positional-params`, `list-append`, `load`, `make-location`, `module-docstring`, `name-conventions`, `native-android`, `native-build`, `native-cc-binary`, `native-cc-common`, `native-cc-debug-package-info`, `native-cc-fdo-prefetch-hints`, `native-cc-fdo-profile`, `native-cc-import`, `native-cc-info`, `native-cc-library`, `native-cc-memprof-profile`, `native-cc-objc-import`, `native-cc-objc-library`, `native-cc-propeller-optimize`, `native-cc-proto`, `native-cc-shared-library`, `native-cc-shared-library-hint-info`, `native-cc-shared-library-info`, `native-cc-test`, `native-cc-toolchain`, `native-cc-toolchain-suite`, `native-java-binary`, `native-java-common`, `native-java-import`, `native-java-info`, `native-java-library`, `native-java-lite-proto`, `native-java-package-config`, `native-java-plugin`, `native-java-plugin-info`, `native-java-proto`, `native-java-runtime`, `native-java-test`, `native-java-toolchain`, `native-package`, `native-proto`, `native-proto-common`, `native-proto-info`, `native-proto-lang-toolchain`, `native-proto-lang-toolchain-info`, `native-py`, `native-sh-binary`, `native-sh-library`, `native-sh-test`, `no-effect`, `output-group`, `overly-nested-depset`, `package-name`, `package-on-top`, `positional-args`, `print`, `provider-params`, `redefined-variable`, `repository-name`, `return-value`, `rule-impl-return`, `string-iteration`, `uninitialized`, `unnamed-macro`, `unreachable`, `unused-variable`. It leaves out `allowed-symbol-load-locations`, `function-docstring-args`, `function-docstring-return`, `unsorted-dict-items`, `skylark-comment` and `skylark-docstring`.

`perlcritic` takes its config from `core/quality/configs/perlcritic/`. It runs severity 1 policies and requires `use strict` and `use warnings`, checked `open`, `close` and other builtin calls, three-argument `open` with lexical handles, and a policy name on every `## no critic`. It bans string `eval`, `return undef`, and `no strict` or `no warnings` without a category. It also requires carping, a `$VERSION`, `/msx` on every regex, constants instead of magic numbers, block form instead of postfix controls, and `q{}` instead of empty quotes. It leaves out only `RequireTidyCode` and `RequireTrailingCommas` (perltidy owns layout), `RequirePodSections` and `ProhibitEvilVariables` (project input), and `ProhibitConstantPragma` (it contradicts `ProhibitMagicNumbers`).

`shellcheck` reports every finding as a `warning`, style findings included, so they fail the default `--fail-on`. The config sets `external-sources=true`, so shellcheck follows `source` lines. It enables the optional checks `add-default-case`, `avoid-negated-conditions`, `avoid-nullary-conditions`, `check-extra-masked-returns`, `check-set-e-suppressed`, `check-unassigned-uppercase`, `deprecate-which`, `quote-safe-variables` and `useless-use-of-cat`.

`psscriptanalyzer` takes its config from `core/quality/configs/psscriptanalyzer/`. It names every rule it runs in `IncludeRules`: the default rules of the pinned PSScriptAnalyzer except `PSAvoidTrailingWhitespace`, which is layout, and `PSUseCompatibleCmdlets`, which needs a target platform profile from the project, plus the formatting and consistency rules it turns on under `Rules`. `PSAvoidLongLines`, the `PSUseCompatible*` rules and `PSUseConstrainedLanguageMode` stay off.

`shfmt` runs in simplify mode, so it also simplifies code. It picks the shell dialect from the shebang or the file extension.

`vale` takes its config from `core/quality/configs/vale/`. It turns on 8 rules at `MinAlertLevel = suggestion` and bases on no style: `Vale.Repetition`, `write-good.Cliches`, `write-good.Passive`, `write-good.TooWordy`, `write-good.Weasel`, `Dx.Filler`, `Dx.Markers` and `Dx.Placeholders`. `typos` checks spelling. `Dx` findings are errors: the markers `TODO`, `FIXME`, `TBD` and `XXX`; the placeholders `lorem ipsum`, `your-*-here`, `<placeholder>` and `as an AI`; and the filler words `it is worth noting`, `delve`, `seamless`, `robust`, `leverage`, `comprehensive` and `game-changer`. Other `vale` findings are warnings.

`typos` checks file names and contents in the default `en` locale, which accepts both US and UK spellings, includes hidden files, and skips lockfiles and generated files.

`checkmake` leaves `minphony` off; every other rule is on. `qmllint` enables the `Void` category, so `void expr` statements are findings. `qmlformat` writes `\n` line endings on every host, and `tombi` and `taplo` share a width of 80 columns.

`luals` takes its config from `core/quality/configs/luals/`. It names each diagnostic it runs in `diagnostics.severity` and `diagnostics.neededFileStatus`, all as errors on every file. The list covers the pinned server's type-check, unbalanced, unused, luadoc, global, ambiguity, await, duplicate, redefined, strict and conventions diagnostics, including `incomplete-signature-doc`, `missing-global-doc` and `missing-local-export-doc`. `trailing-space` is left to the formatter, the `codestyle` diagnostics stay off, and `no-unknown` stays off because it is project input: it flags each value from a third-party module the server cannot resolve, and a project has to supply type stubs for them. `selene` denies `high_cyclomatic_complexity` at its default maximum of 40.

`hlint` takes its config from `core/quality/configs/hlint/`. It turns on every hint group the pinned hlint ships except `codeworld`, `testing`, `monomorphic`, `partial-strict`, `dollar`, `use-lens` and `generalise-for-conciseness`, and bans the functions `head`, `tail`, `init`, `last`, `fromJust`, `!!`, `read`, `error`, `undefined`, `unsafePerformIO`, `unsafeCoerce`, `trace`, `traceShow`, `traceM`, `foldl1`, `foldr1`, `maximum`, `minimum` and `genericIndex`, the modules `Debug.Trace`, `System.IO.Unsafe` and `Unsafe.Coerce`, and every `OPTIONS_GHC` flag; set compiler flags in `ghcopts`. These bans are errors.

`zanuda` takes its config from `core/quality/configs/zanuda/`. It enables every lint of the pinned zanuda except `top_file_license`, `on_offer_prologue`, `on_offer_epilogue`, `mutability_check` and `no_docs_parsetree`. A test reads the pinned lint list.

`dart` takes its config from `core/quality/configs/dart/`. It turns on `strict-casts`, `strict-inference` and `strict-raw-types` and every lint of the pinned analyzer except incompatible pairs, `do_not_use_environment`, `one_member_abstracts` and the Flutter-codebase rules `diagnostic_describe_all_properties` and `flutter_style_todos`.

`spotbugs` runs at max effort, and the shipped filter XML sets the confidence threshold. A bound `spotbugs_config` is used as an `-exclude` filter with `-low`, so it exposes every low-confidence finding.

`credo` takes its config from `core/quality/configs/credo/`. It runs Credo in strict mode with the warning, refactor, readability and design checks, including `IoInspect`, `Dbg`, `IoPuts`, `UnsafeToAtom`, `UnsafeExec`, `MixEnv`, `LeakyEnvironment`, `Specs`, `ImplTrue`, `WithCustomTaggedTuple`, `SkipTestWithoutComment`, `TagTODO`, `TagFIXME` and `UnusedVariableNames`.

`elvis` takes its config from `core/quality/configs/elvis/`. It lists 53 `elvis_style` rules instead of the `erl_files_strict` ruleset: `abc_size`, `always_shortcircuit`, `atom_naming_convention`, `behaviour_spelling`, `code_complexity`, `consistent_ok_error_spec`, `consistent_variable_naming`, `dont_repeat_yourself`, `export_used_types`, `expression_can_be_simplified`, `function_naming_convention`, `generic_type`, `guard_operators`, `macro_naming_convention`, `max_anonymous_function_arity`, `max_anonymous_function_clause_length`, `max_anonymous_function_length`, `max_function_arity`, `max_function_clause_length`, `max_function_length`, `max_map_type_keys`, `max_module_length`, `max_record_fields`, `module_naming_convention`, `ms_transform_included`, `no_behavior_info`, `no_block_expressions`, `no_boolean_in_comparison`, `no_catch_expressions`, `no_common_caveats_call`, `no_debug_call`, `no_deep_nesting`, `no_god_modules`, `no_if_expression`, `no_import`, `no_init_lists`, `no_invalid_dynamic_calls`, `no_match_in_condition`, `no_nested_try_catch`, `no_operation_on_same_value`, `no_receive_without_timeout`, `no_single_clause_case`, `no_single_match_maybe`, `no_spec_with_records`, `no_throw`, `no_used_ignored_variables`, `param_pattern_matching`, `prefer_strict_generators`, `private_data_types`, `simplify_anonymous_functions`, `state_record_and_type`, `strict_term_equivalence`, `variable_naming_convention`. `.hrl` files get the subset that applies to headers. It leaves out the layout rules, which `erlfmt` checks, and `prefer_robot_butt`, `numeric_format`, `prefer_sigils`, `prefer_unquoted_atoms`, `macro_definition_parentheses`, `no_author`, `no_macros`, `no_call` and `prefer_include`.

`dialyzer` runs with `-Wunmatched_returns`, `-Wmissing_return`, `-Wextra_return`, `-Werror_handling` and `-Wunderspecs`. Its findings are errors.

With warnings as errors on, `erlc` compiles with `-Werror`, `+warn_untyped_record`, `+warn_unused_import` and `+warn_export_all`. Test apps, `testonly` bytecode and Common Test suites get `+nowarn_export_all` in its place. An `erlang_app` that lists `srcs`, as Gazelle writes them, compiles with the default erlc options, `-Werror` included, and gets none of the other flags. Third-party Hex apps build with `warnings_as_errors = False`. `warnings_as_errors = False` on a target, or `--@rules_dx//config:warnings_as_errors=false`, turns all of them off.

`govet`, `errcheck` and `staticcheck` take their configs from `core/quality/configs/`. `govet` runs the `go vet` defaults plus `atomicalign`, `deepequalerrors`, `gofixdirective`, `httpmux`, `inline`, `nilness`, `reflectvaluecompare`, `scannererr`, `shadow` in strict mode, `sortslice`, `sqlrowserr` and `unusedwrite` and the `modernize` suite, plus `bodyclose`, `errorlint`, `exhaustive`, `noctx` and `sqlclosecheck`. errcheck reports `_ = f()`, unchecked type assertions such as `v.(string)`, and errors from `Close` and `fmt.Fprint*`. staticcheck runs an explicit list of 145 checks from the `SA`, `S`, `ST` and `QF` groups plus `U1000`. It leaves out `SA9003`, the naming and comment-style checks `ST1003`, `ST1015`, `ST1016` and `ST1020`-`ST1023`, and the quick fixes `QF1001`-`QF1003`, `QF1005`-`QF1008` and `QF1011`. Its `SA` findings are errors; `S`, `ST` and `U1000` findings are warnings. The editor settings that `dx adopt` writes set gopls `ui.diagnostic.staticcheck` to `false` and turn on the same `govet` and `staticcheck` checks by name in `ui.diagnostic.analyses`.

`fortitude` takes its config from `core/quality/configs/fortitude/`. It selects 100 stable rules, with a 100-column line limit and no preview rules: `C001`, `C002`, `C003`, `C011`, `C021`, `C022`, `C043`, `C051`, `C061`, `C071`, `C072`, `C081`, `C082`, `C091`, `C092`, `C101`, `C121`, `C122`, `C131`, `C132`, `C141`, `C142`, `C143`, `C151`, `C152`, `C161`, `C171`, `C181`, `C182`, `C183`, `C191`, `E000`, `E001`, `E011`, `FORT001`, `FORT002`, `FORT003`, `FORT004`, `FORT005`, `MOD001`, `MOD002`, `MOD011`, `MOD021`, `MOD031`, `MOD041`, `MOD051`, `MOD201`, `OB011`, `OB012`, `OB013`, `OB021`, `OB031`, `OB041`, `OB051`, `OB061`, `OB071`, `OB081`, `OB091`, `OB092`, `OB093`, `OB094`, `OB201`, `OB211`, `PORT001`, `PORT011`, `PORT012`, `PORT021`, `PORT031`, `S001`, `S002`, `S061`, `S071`, `S081`, `S082`, `S091`, `S101`, `S102`, `S103`, `S104`, `S201`, `S211`, `S212`, `S221`, `S231`, `S232`, `S233`, `S241`, `S242`, `S251`, `S252`, `S253`, `S254`, `S255`, `S261`, `S262`, `S263`, `S271`, `S291`, `S901` and `S902`. It leaves out `C031` and `C032`. Its `C`, `OB` and `PORT` findings are errors; the rest are warnings.

`dscanner` takes its config from `core/quality/configs/dscanner/`. It enables the bug checks (`exception_check`, `delete_check`, `trust_too_much`, `useless_assert_check`, `unused_variable_check`, `unused_parameter_check`, `auto_function_check`, `comma_expression_check`, `backwards_range_check`, `length_subtraction_check`, `if_else_same_check`, `logical_precedence_check`, `duplicate_attribute`, `asm_style_check` and `final_attribute_check`) next to the checks D-Scanner enables itself.

`ruff` takes its config from `core/quality/configs/ruff/`. It selects an explicit list of stable rules, never a whole prefix. It leaves out style-only rules that the formatter or taste covers, such as `COM812`, `E501`, `Q000`, `W291`, docstring layout and `TODO` tag rules, and the project-input rules `CPY001`, `INP001` and `S603`. Test files skip `S101`, and notebooks skip `T201`. `ARG` applies to test files.

`ty` takes its config from `core/quality/configs/ty/`. `error-on-warning` fails the run on any warning. It sets these 147 rules to `error`, with no `all`: `abstract-and-final-method`, `abstract-class-instantiation`, `abstract-method-in-final-class`, `ambiguous-protocol-member`, `assert-type-unspellable-subtype`, `blanket-ignore-comment`, `call-abstract-method`, `call-non-callable`, `call-top-callable`, `conflicting-declarations`, `conflicting-metaclass`, `cyclic-class-definition`, `cyclic-type-alias-definition`, `dataclass-field-order`, `deprecated`, `disjoint-cast`, `division-by-zero`, `duplicate-base`, `duplicate-kw-only`, `dynamic-function-decorator-return`, `empty-body`, `escape-character-in-forward-annotation`, `experimental-syntax`, `final-on-non-method`, `final-without-value`, `ignore-comment-unknown-rule`, `implicit-concatenated-string-type-annotation`, `import-not-found`, `incompatible-attribute-override`, `incompatible-method-override`, `incompatible-mutable-override`, `incompatible-property-override`, `inconsistent-mro`, `inconsistent-overload-decorator`, `inconsistent-overload-implementation`, `index-out-of-bounds`, `ineffective-final`, `instance-layout-conflict`, `invalid-argument-type`, `invalid-assignment`, `invalid-attribute-access`, `invalid-await`, `invalid-base`, `invalid-context-manager`, `invalid-dataclass`, `invalid-dataclass-override`, `invalid-declaration`, `invalid-enum-member-annotation`, `invalid-exception-caught`, `invalid-explicit-override`, `invalid-frozen-dataclass-subclass`, `invalid-generic-class`, `invalid-generic-enum`, `invalid-ignore-comment`, `invalid-init-type-variable`, `invalid-legacy-positional-parameter`, `invalid-legacy-type-variable`, `invalid-match-pattern`, `invalid-metaclass`, `invalid-module-getattr-call`, `invalid-named-tuple`, `invalid-named-tuple-override`, `invalid-newtype`, `invalid-parameter-default`, `invalid-paramspec`, `invalid-protocol`, `invalid-return-type`, `invalid-super-argument`, `invalid-syntax-in-forward-annotation`, `invalid-total-ordering`, `invalid-type-alias-type`, `invalid-type-arguments`, `invalid-type-checking-constant`, `invalid-type-form`, `invalid-type-guard-definition`, `invalid-type-variable-bound`, `invalid-type-variable-constraints`, `invalid-type-variable-default`, `invalid-typed-dict-field`, `invalid-typed-dict-header`, `invalid-typed-dict-key`, `invalid-typed-dict-statement`, `invalid-yield`, `isinstance-against-protocol`, `isinstance-against-typed-dict`, `lost-keyword-for-regular-parameter`, `mismatched-sentinel-name`, `mismatched-type-name`, `misplaced-overload-decorator`, `missing-argument`, `missing-attribute`, `missing-overload-implementation`, `missing-override-decorator`, `missing-slot`, `missing-type-argument`, `missing-typed-dict-key`, `missing-union-attribute`, `no-matching-overload`, `non-callable-init-subclass`, `non-literal-typed-dict-key`, `not-iterable`, `not-subscriptable`, `override-of-final-method`, `override-of-final-variable`, `parameter-already-assigned`, `positional-only-parameter-as-kwarg`, `possibly-missing-attribute`, `possibly-missing-implicit-call`, `possibly-missing-import`, `possibly-missing-submodule`, `possibly-unresolved-reference`, `pydantic-discarded-extra-argument`, `raw-string-type-annotation`, `redundant-cast`, `redundant-condition`, `redundant-final-classvar`, `renamed-rule-in-ignore-comment`, `shadowed-type-variable`, `single-overload`, `static-assert-error`, `subclass-of-dataclass-with-order`, `subclass-of-final-class`, `super-call-in-named-tuple-method`, `too-many-positional-arguments`, `truthiness-test-of-callable`, `truthiness-test-of-iterable`, `truthiness-test-of-none-union`, `type-assertion-failure`, `unavailable-implicit-super-arguments`, `unbound-type-variable`, `undefined-reveal`, `unknown-argument`, `unknown-typed-dict-constructor-key`, `unresolved-global`, `unresolved-reference`, `unsound-assignment`, `unsound-return-statement`, `unsound-yield`, `unsupported-base`, `unsupported-bool-conversion`, `unsupported-dynamic-base`, `unsupported-operator`, `unused-awaitable`, `unused-ignore-comment`, `unused-type-ignore-comment`, `useless-overload-body` and `zero-stepsize-in-slice`. So a blanket `# ty: ignore`, an unused suppression comment and `division-by-zero` fail. It leaves out `redundant-condition-strict` and `missing-direct-dependency`.

`rubocop` takes its config from `core/quality/configs/rubocop/`. It sets `DisabledByDefault` and enables 385 listed cops, so only those run: every `Layout` cop, the `Lint` cops of the pinned rubocop including the pending ones, the `Security` cops, a few `Style`, `Naming`, `Bundler`, `Gemspec`, `Migration`, `Performance` and `RSpec` cops, the `Minitest` cops that catch broken tests, and `Sorbet/ForbidTUnsafe`, `Sorbet/ForbidTUntyped` and `Sorbet/StrictSigil`. `Metrics` and the style-only cops are off, and `NewCops` is `disable`, so a rubocop upgrade adds no cop. Security cops report as errors, the rest as warnings.

### JVM and .NET

| Tool | Checks | Not on |
| --- | --- | --- |
| `google_java_format` | Format Java | |
| `pmd`, `spotbugs` | Lint Java | |
| `javac` | Typecheck Java | |
| `ktfmt` | Format Kotlin | |
| `detekt` | Lint Kotlin | |
| `kotlinc` | Typecheck Kotlin | |
| `scalafmt` | Format Scala | |
| `scalafix` | Lint Scala | |
| `scalac` | Typecheck Scala | |
| `csharpier` | Format C# | |
| `roslyn` | Lint C# | |
| `csc` | Typecheck C# | |
| `fantomas` | Format F# | |
| `fsharplint` | Lint F# | |
| `fsc` | Typecheck F# | |

### Scripting languages

| Tool | Checks | Not on |
| --- | --- | --- |
| `ruff` | Format and lint Python and Jupyter; audit | |
| `pydoclint` | Lint Python | |
| `ty` | Typecheck Python and Jupyter | |
| `rubocop` | Format and lint Ruby | |
| `sorbet` | Typecheck Ruby | `windows_x86_64`, `windows_arm64` |
| `phpcs` | Lint PHP | `windows_arm64` |
| `phpstan` | Typecheck PHP | `windows_arm64` |
| `perltidy` | Format Perl | |
| `perlcritic` | Lint Perl | |
| `stylua` | Format Lua | |
| `selene` | Lint Lua | `windows_arm64` |
| `luals` | Typecheck Lua | |
| `julia_format` | Format Julia | `windows_arm64` |
| `julialint` | Lint Julia | `windows_arm64` |
| `jet` | Typecheck Julia | |
| `mix_format` | Format Elixir | |
| `credo` | Lint Elixir | |
| `dialyzer` | Typecheck Erlang and Elixir | |
| `erlfmt` | Format Erlang | |
| `elvis` | Lint Erlang | |
| `erlc` | Typecheck Erlang | |
| `elixirc` | Typecheck Elixir | `windows_x86_64`, `windows_arm64` |
| `ormolu` | Format Haskell | |
| `hlint` | Lint Haskell | |
| `weeder` | Lint Haskell for unused code | `windows_arm64` |
| `ghc` | Typecheck Haskell | |
| `topiary` | Format OCaml | |
| `zanuda` | Lint OCaml | `windows_x86_64`, `windows_arm64` |
| `ocaml` | Typecheck OCaml (opt-in) | |
| `dart` | Format, lint and typecheck Dart | |
| `psscriptanalyzer` | Format and lint PowerShell | |
| `shfmt` | Format shell | |
| `shellcheck` | Lint shell | |
| `qmlformat` | Format QML | |
| `qmllint` | Lint and typecheck QML | |

### Web

| Tool | Checks | Not on |
| --- | --- | --- |
| `biome` | Format and lint JavaScript, TypeScript, JSON | |
| `eslint` | Lint Astro, JavaScript, MDX, Svelte, TSX, TypeScript, Vue | |
| `tsc` | Typecheck Astro, JavaScript, JSX, MDX, Svelte, TSX, TypeScript, Vue | |
| `prettier` | Format Astro, CSS, HTML, JSON, Svelte, TypeScript, Vue, GraphQL | |
| `stylelint` | Lint CSS, SCSS, Less | |
| `graphql_eslint` | Lint GraphQL | |
| `remark` | Format MDX | |
| `djlint` | Format and lint HTML templates | |

`eslint` takes its config from `core/quality/configs/eslint/`. In `.jsx` and `.tsx` files it turns on these 60 `@eslint-react` rules as errors, with no preset such as `recommended-typescript`: `dom-no-dangerously-set-innerhtml`, `dom-no-dangerously-set-innerhtml-with-children`, `dom-no-find-dom-node`, `dom-no-flush-sync`, `dom-no-hydrate`, `dom-no-missing-button-type`, `dom-no-missing-iframe-sandbox`, `dom-no-render`, `dom-no-render-return-value`, `dom-no-script-url`, `dom-no-unsafe-iframe-sandbox`, `dom-no-unsafe-target-blank`, `dom-no-use-form-state`, `dom-no-void-elements-with-children`, `jsx-no-children-prop`, `jsx-no-children-prop-with-children`, `jsx-no-comment-textnodes`, `jsx-no-key-after-spread`, `jsx-no-leaked-dollar`, `jsx-no-leaked-semicolon`, `jsx-no-namespace`, `jsx-no-useless-fragment`, `no-access-state-in-setstate`, `no-array-index-key`, `no-children-count`, `no-children-for-each`, `no-children-map`, `no-children-only`, `no-children-to-array`, `no-class-component`, `no-clone-element`, `no-component-will-mount`, `no-component-will-receive-props`, `no-component-will-update`, `no-context-provider`, `no-create-ref`, `no-direct-mutation-state`, `no-forward-ref`, `no-missing-key`, `no-misused-capture-owner-stack`, `no-nested-component-definitions`, `no-nested-lazy-component-declarations`, `no-set-state-in-component-did-mount`, `no-set-state-in-component-did-update`, `no-set-state-in-component-will-update`, `no-unnecessary-use-prefix`, `no-unsafe-component-will-mount`, `no-unsafe-component-will-receive-props`, `no-unsafe-component-will-update`, `no-unstable-context-value`, `no-unstable-default-props`, `no-unused-class-component-members`, `no-use-context`, `rsc-function-definition`, `web-api-no-leaked-event-listener`, `web-api-no-leaked-fetch`, `web-api-no-leaked-intersection-observer`, `web-api-no-leaked-interval`, `web-api-no-leaked-resize-observer` and `web-api-no-leaked-timeout`. It also turns on these 16 `react-hooks` rules: `config`, `error-boundaries`, `exhaustive-deps`, `gating`, `globals`, `immutability`, `incompatible-library`, `preserve-manual-memoization`, `purity`, `refs`, `rules-of-hooks`, `set-state-in-effect`, `set-state-in-render`, `static-components`, `unsupported-syntax` and `use-memo`. It leaves out the `@eslint-react` `naming-convention-*` rules and `use-state`, and the hook rules that `react-hooks` already checks.

### Config, data and build files

| Tool | Checks | Not on |
| --- | --- | --- |
| `tombi` | Format and lint TOML | |
| `taplo` | Format, lint and typecheck TOML (schema validation from `#:schema` or `.taplo.toml` rules; a remote `#:schema` URL validates against its `json_schema(url = ...)` copy) | |
| `yamlfmt`, `yamllint` | Format and lint YAML | |
| `xml_check` | Check XML is well-formed | |
| `prettier` | Format XML, Ansible, Kubernetes, Dockerfile, Gherkin, PHP, API specs | |
| `sqlfluff` | Format and lint SQL | |
| `buildifier` | Format and lint Starlark | |
| `cmakelint`, `gersemi` | Lint and format CMake | |
| `checkmake`, `mbake` | Lint and format Make | |
| `docstrfmt` | Format reStructuredText | |
| `hadolint` | Lint Dockerfiles | |
| `actionlint` | Lint GitHub workflows | |
| `zizmor` | Lint GitHub workflows | |
| `ansible_lint` | Lint Ansible | `windows_x86_64`, `windows_arm64` |
| `kubeconform` | Validate Kubernetes manifests | |
| `helm` | Lint Helm charts and validate rendered manifests | |
| `terraform` | Format and typecheck Terraform | |
| `tflint` | Lint Terraform | |
| `bicep` | Format and lint Bicep | |
| `cfn_lint` | Lint CloudFormation | |
| `trivy_config` | Lint Dockerfiles, Kubernetes, Helm charts, Terraform, CloudFormation and Bicep (through `bicep build`) for misconfigurations at every severity | |
| `trivy_image_config` | Lint the user, healthcheck and secrets in the image config of an `oci_image_from_binary` image, offline | |
| `container_structure_test` | Typecheck the config, files and licenses of an `oci_image_from_binary` image against its `structure_tests` configs with the tar driver, without a container runtime | |
| `nixfmt` | Format Nix | `windows_x86_64`, `windows_arm64` |
| `deadnix` | Lint Nix | `windows_arm64` |
| `opa` | Format and typecheck Rego | |
| `regal` | Lint Rego | |
| `cue` | Format and typecheck CUE | |
| `pkl` | Format and typecheck Pkl | |
| `pkl_lsp` | Lint Pkl | |
| `jsonnetfmt`, `jsonnet_lint` | Format and lint Jsonnet | |
| `redocly` | Lint OpenAPI and AsyncAPI | |
| `gplint` | Lint Gherkin | |
| `notebook_outputs` | Lint Jupyter notebooks for stored outputs | |
| `keep_sorted` | Lint `keep-sorted` blocks in text | |
| `typos` | Spell check source, docs and text, and fix with `--apply`. File name typos are reported but `--apply` does not rename files. Add words to `typos.toml` at the repo root | |

taplo never downloads a remote `#:schema` URL. To validate such a file, check in a copy of the schema and bind it to the target:

```starlark
load("@rules_dx//core:defs.bzl", "json_schema", "json_schemas")

json_schema(
    name = "security_schema",
    src = "security.schema.json",
    url = "https://github.com/devhusdk/rules_dx/releases/latest/download/security.schema.json",
)

json_schemas(
    name = "json_schemas",
    schemas = [":security_schema"],
)
```

List `:json_schemas` in the `aspect_hints` of the target that owns the TOML file. Without a copy for the URL, `dx typecheck` reports a `taplo/schema-offline` warning that names the URL, and the file is not validated.

### Schema languages

| Tool | Checks | Not on |
| --- | --- | --- |
| `buf` | Format, lint and typecheck (`buf build`) Protocol Buffers; breaking changes with `dx lint --breaking-against` | |
| `flatc` | Lint and typecheck FlatBuffers | |
| `capnp` | Lint and typecheck Cap'n Proto | |
| `thrift` | Lint and typecheck Thrift | |
| `avro_tools` | Lint and typecheck Avro | |

Schema languages have no formatter, so `--apply` has nothing to fix for them.

`buf` takes its config from `core/quality/configs/buf/`. It lints with these 45 rules, not a category such as `STANDARD`: `COMMENT_ENUM`, `COMMENT_ENUM_VALUE`, `COMMENT_FIELD`, `COMMENT_MESSAGE`, `COMMENT_ONEOF`, `COMMENT_RPC`, `COMMENT_SERVICE`, `DIRECTORY_SAME_PACKAGE`, `ENUM_FIRST_VALUE_ZERO`, `ENUM_NO_ALLOW_ALIAS`, `ENUM_PASCAL_CASE`, `ENUM_VALUE_PREFIX`, `ENUM_VALUE_UPPER_SNAKE_CASE`, `ENUM_ZERO_VALUE_SUFFIX`, `FIELD_LOWER_SNAKE_CASE`, `FIELD_NOT_REQUIRED`, `FILE_LOWER_SNAKE_CASE`, `IMPORT_NO_PUBLIC`, `IMPORT_USED`, `MESSAGE_PASCAL_CASE`, `ONEOF_LOWER_SNAKE_CASE`, `PACKAGE_DEFINED`, `PACKAGE_DIRECTORY_MATCH`, `PACKAGE_LOWER_SNAKE_CASE`, `PACKAGE_NO_IMPORT_CYCLE`, `PACKAGE_SAME_CSHARP_NAMESPACE`, `PACKAGE_SAME_DIRECTORY`, `PACKAGE_SAME_GO_PACKAGE`, `PACKAGE_SAME_JAVA_MULTIPLE_FILES`, `PACKAGE_SAME_JAVA_PACKAGE`, `PACKAGE_SAME_PHP_NAMESPACE`, `PACKAGE_SAME_RUBY_PACKAGE`, `PACKAGE_SAME_SWIFT_PREFIX`, `PACKAGE_VERSION_SUFFIX`, `PROTOVALIDATE`, `RPC_NO_CLIENT_STREAMING`, `RPC_NO_SERVER_STREAMING`, `RPC_PASCAL_CASE`, `RPC_REQUEST_RESPONSE_UNIQUE`, `RPC_REQUEST_STANDARD_NAME`, `RPC_RESPONSE_STANDARD_NAME`, `SERVICE_PASCAL_CASE`, `SERVICE_SUFFIX`, `STABLE_PACKAGE_NO_IMPORT_UNSTABLE` and `SYNTAX_SPECIFIED`. Comment ignores are off. `dx lint --breaking-against` checks the `FILE` breaking rules.

### Docs and markup

| Tool | Checks | Not on |
| --- | --- | --- |
| `lychee` | Check links in Markdown, MDX, reStructuredText, AsciiDoc and HTML; local paths and `#anchors`, and with `dx lint --online` external links too | |
| `markdown_check` | Lint Markdown | |
| `vale` | Lint Markdown, AsciiDoc, reStructuredText prose | |
| `typstyle` | Format Typst | |
| `tinymist` | Lint Typst | |
| `latexindent` | Format LaTeX | |
| `chktex` | Lint LaTeX | |

### FlatBuffers

Select `flatc` in a `flatbuffers` family in `dx.toml`. The family is opt-in. See the [config reference](config.md#dxtoml).

```toml
[families.flatbuffers]
lint = ["flatc"]
```

```python
load("@rules_dx//flatbuffers:defs.bzl", "flatbuffers_library")

flatbuffers_library(
    name = "order",
    srcs = ["order.fbs"],
    deps = ["//item"],
)
```

```sh
dx lint //api/...
```

List the package files in `srcs` and the libraries they include in `deps`. An include that is not a declared input fails with `include '<path>' is outside the declared inputs of <schema>`. An include `flatc` cannot find reports `unable to load include file`. Warnings fail the lint.

#### Breaking-change check

`flatbuffers_conform_test` runs `flatc --conform` of a `library` against a `baseline`. Both are `flatbuffers_library` targets. A breaking change fails `bazel test` with flatc's message, for example `schemas don't conform: field deleted: Shape.name`.

```python
load("@rules_dx//flatbuffers:defs.bzl", "flatbuffers_conform_test")

flatbuffers_conform_test(
    name = "order_conform_test",
    baseline = "//api/v1:order",      # or "@schema_v1//:order"
    library = ":order",
)
```

Set `root` and `baseline_root` when a library owns more than one schema.

## Tool config files

Each tool reads its own native config file at the repo root. The table lists the file, whether dx can extend the dx base from it, and where the shipped config comes from. Tag a target `no-lint` or `no-format` to skip it.

A bound ruff config runs with its own directory as the project root, the same as ruff's own discovery, so `src`, `exclude` and `per-file-ignores` resolve against that directory.

A bound regal config may not set `capabilities.from.url`, use YAML aliases, merge keys or tags. `capabilities.from.file` must be a relative forward-slash path without `.` or `..` segments. Use `capabilities.from.engine` and `version` to pin capabilities.

A bound or root `buf.yaml` may not list `deps`, in v1 or v2, or in a v2 `modules` entry, and may not use YAML aliases, merge keys or tags. `dx` runs buf offline. Declare imported protos as `proto_library` deps instead.

trivy config and terraform typecheck read a Terraform file (`.tf` or `.tf.json`) only when every `module` it calls has a plain `./` or `../` string `source` that stays inside the target's files, and the same holds for every local module those call. Otherwise the file gets a `dx/terraform-module-source` error and the tool skips it (terraform typecheck skips that whole directory). terraform typecheck also checks the `module` blocks in the `run` blocks of test files (`.tftest.hcl` or `.tftest.json`) in the directory and in its `tests` directory, and the Terraform files a dependency keeps in the same directory. A problem in a dependency's file lands on one of your files and names the dependency's file. Vendor the module into your repo and point `source` at that directory.

### Change a rule

Edit the tool's own root file. Where the Base column of the [tool table](../../quality-configs.md#native-files) says `extends`, the file extends the dx base, so your edit is the only thing you keep. Where it says `override copy`, the root file is a copy of the base, and you edit the copy.

rules_dx ships one strict config per tool. To change it, point the tool at your own config: edit the tool's root file, bind `clang_tidy_config`, or set `--@rules_dx//config:config_<tool>` to a `<tool>_config` target. The flag applies when your policy uses the default shipped bases or extends the default policy. A hand-written `workspace_policy` without `shipped_bases` ignores it. [Quality configs](../../quality-configs.md) lists each shipped config.

Formatters run on their tool defaults. dx ships no style for them, and `dx init` writes no formatter file.
