# Quality tools

This page helps you see which tools check your files, change a rule and swap in your own build of a tool.

[`dx lint`, `dx typecheck` and `dx format`](quality.md) run them. To change a ruff or biome rule, edit the `ruff.toml` or `biome.json` that dx wrote in the workspace root:

```toml
extend = ".cache/dx/config/ruff/base.toml"
line-length = 120
```

For another tool, start from a copy of the shipped config:

```sh
dx config override taplo
```

This writes `.taplo.toml`. Edit it and run `dx lint` again.

Every tool runs by default for each language it supports, except those [Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists. To pick others, see [Choose tools](quality.md#choose-tools).

## Change a rule

The [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files) names the file each tool reads and which configs you can copy. The shipped configs are in [`core/quality/configs`](https://github.com/devhusdk/rules_dx/tree/main/core/quality/configs).

You can change a config in four ways:

- **Root file.** Put the tool's own config file, such as `ruff.toml` or `.rubocop.yml`, at the workspace root, and dx uses it instead of its own. What some may hold: [RuboCop](config.md#rubocop-config), [PHPStan](config.md#phpstan-config), [detekt](config.md#detekt-config), [Stylelint](config.md#stylelint-suppressions), [ESLint](config.md#eslint-suppressions), [ansible-lint](config.md#ansible-lint-config), [Redocly](config.md#redocly-config), [actionlint](config.md#actionlint-config), [configs you copy](config.md#configs-you-copy).
- **Subfolder.** For many tools, a config in a folder [replaces the root one for the files below it](config.md#config-in-a-subfolder). The [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files) says which.
- **One target.** Wrap the file in a `dx_tool_config` and list it in the target's `aspect_hints`. Some formatters [do not take one](config.md#config-for-one-target).
- **Every target, from any path.** Set `--@rules_dx//config:config_<tool>` in `.bazelrc`. A `workspace_policy` of your own ignores this unless it sets `shipped_bases` or extends the default.

Some tools read a root file dx does not pick up by itself. dx then warns:

```text
dx: warning: dx check does not read .globalconfig for roslyn; wrap it in a dx_tool_config and set --@rules_dx//config:config_roslyn in .bazelrc
```

Do what it says. There is no warning when `.bazelrc` sets your own `--@rules_dx//config:workspace`.

```starlark
load("@rules_dx//core:defs.bzl", "dx_tool_config")

dx_tool_config(
    name = "roslyn_config",
    src = ".globalconfig",
    tool = "roslyn",
)
```

```text
build --@rules_dx//config:config_roslyn=//:roslyn_config
```

`dx_tool_config` does not check the file in its `src`; `dx generate` lists it in a library. To skip a check for one target, tag it `no-lint`, `no-format` or `no-typecheck`.

## Skip one linter

To skip one linter for a target and keep the others, tag it `no-lint-<tool>`:

```starlark
java_library(
    name = "generated",
    srcs = ["Generated.java"],
    tags = ["no-lint-pmd"],
)
```

- Write the tool as `dx lint` prints it in `[tool/rule]`, for example `no-lint-clang_tidy`. A name dx doesn't know fails the build of the package.
- `dx lint` prints a note with the files the linter skipped.
- A tool that doesn't run on the target changes nothing. The tag turns off linting only, so the tool still formats and type-checks.

## Tool config files

Some tools limit what your config may say:

- `ruff` resolves `src`, `exclude` and `per-file-ignores` against the config file's directory.
- Files named by `extend` (`ruff.toml`), `extends` (`biome.json`), `StylesPath` (`.vale.ini`), `inherit_from` (`.rubocop.yml`) and `phpstan.neon` must be in the repo, or be a base under `.cache/dx/config/`.
- `buf.yaml` may not list `deps` or use YAML merge keys or tags, because `buf` runs offline. Declare imported protos in `deps` of the `protobuf_library`.
- The `regal` config may not set `capabilities.from.url` or use merge keys or tags; `capabilities.from.file` must be relative without `..`.
- `sqlfluff` ignores inline `noqa`.
- With your config, `spotbugs` treats it as an exclude filter and reports low-confidence findings too.

### A buf module in a folder

When your `.proto` files are in a folder, name it in `buf.yaml` and give `protobuf_library` the same folder as `strip_import_prefix`:

```yaml
---
version: v2
modules:
  - path: proto
lint:
  use:
    - STANDARD
```

## Use your own build of a tool

Wrap the program in a `dx_quality_tool` and point the tool's flag at it:

```starlark
# tools/BUILD.bazel
load("@rules_dx//core:defs.bzl", "dx_quality_tool")

dx_quality_tool(
    name = "my_ruff",
    binary = ":my_ruff_bin",
)
```

```sh
dx lint -- --@rules_dx//config:tool_ruff=//tools:my_ruff
```

A Python tool must build on its own: if its packages come from a `dep_group`, set that on its `python_binary`.

Put the flag in `.bazelrc` to use it every time. Findings keep the tool's name, and `@rules_dx//config:tool_<name>_default` is the shipped build.

The flag is `tool_<name>`, except that `errcheck`, `govet` and `staticcheck` share `tool_golint`, the trivy tools share `tool_trivy`, and `avro_tools` uses `tool_avro`. Tools from a Bazel toolchain, such as `clippy`, have no flag; change the toolchain.

## Native languages

| Tool                               | Checks                                                                       | Not on                                                              |
| ---------------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| `clang_format`                     | Format C, C++, CUDA, Objective-C                                             |                                                                     |
| `clang_tidy`                       | Lint C, C++, CUDA, Objective-C                                               | CUDA: not on macOS or Windows; Objective-C: not on Linux or Windows |
| `clang_syntax`                     | Typecheck C, C++, Objective-C with `-fsyntax-only`                           | Objective-C: not on Linux or Windows                                |
| `nvcc_syntax`                      | Typecheck CUDA with `nvcc -cuda`                                             | `macos_arm64`                                                       |
| `rustfmt`                          | Format Rust                                                                  |                                                                     |
| `clippy`                           | Lint Rust                                                                    |                                                                     |
| `rustc`                            | Typecheck Rust with `--emit=metadata`, without linking test or binary crates |                                                                     |
| `gofumpt`                          | Format Go                                                                    |                                                                     |
| `govet`, `staticcheck`, `errcheck` | Lint Go                                                                      |                                                                     |
| `gotype`                           | Typecheck Go                                                                 |                                                                     |
| `modfmt`                           | Format `go.mod`                                                              |                                                                     |
| `zig_fmt`                          | Format Zig                                                                   |                                                                     |
| `zig_ast_check`                    | Lint Zig                                                                     |                                                                     |
| `zig`                              | Typecheck Zig                                                                |                                                                     |
| `dscanner`                         | Lint D                                                                       |                                                                     |
| `ldc`                              | Typecheck D                                                                  |                                                                     |
| `fortitude`                        | Lint Fortran                                                                 |                                                                     |
| `flang`                            | Typecheck Fortran                                                            |                                                                     |
| `swift_format`                     | Format Swift                                                                 |                                                                     |
| `swift_lint`, `swiftlint`          | Lint Swift                                                                   |                                                                     |
| `swiftc`                           | Typecheck Swift                                                              |                                                                     |

### C, C++, CUDA and Objective-C

- `clang_syntax` and `nvcc_syntax` rerun your compile commands without writing objects; `nvcc_syntax` is slow. Turn one off with `typecheck = []` for `cc` or `cuda` in a [`dx.tools` tag](config.md#dxtools).
- Headers are checked through the sources that include them. In a header-only library, each header is checked on its own, except `cuda_library` (skipped by `nvcc_syntax`). A library of only `.inc`, `.inl`, `.ipp` or `.tcc` files is skipped.
- `clang_tidy` reports findings in a target's sources and in the headers it lists in `hdrs`, `srcs` or `textual_hdrs`.
- `clang_tidy` fails on a compiler flag it can't model and names it.

### Rust

- `clippy` warnings are errors. Tests skip some lints, such as `unwrap_used`.
- `#[allow]` is a finding. Use `#[expect(<lint>, reason = "...")]`.
- A crate uses the nearest `clippy.toml` or `.clippy.toml` at or above its root source file (`.clippy.toml` wins, files don't merge). Test targets use only the root one. Set `clippy_config` on a target to give it another.
- `unsafe` is a finding. Set `allow_unsafe_code = True` on the target and write a `// SAFETY:` comment per block. It can't be combined with `lint_config`.

### Go

- `errcheck` also reports `_ = f()` and unchecked type assertions.
- `govet` adds `exitdefer` (`os.Exit` or `log.Fatal` after a `defer`) and `insecuretls` (`InsecureSkipVerify: true` or `ssh.InsecureIgnoreHostKey()` outside tests, unless the file verifies itself).
- `//lint:ignore` needs a reason.

### Zig

`zig_ast_check` also fails on:

| Rule                | Pattern                                                               |
| ------------------- | --------------------------------------------------------------------- |
| `catch_unreachable` | `catch unreachable`                                                   |
| `empty_catch`       | `catch {}`                                                            |
| `debug_print`       | `std.debug.print` outside a `test` block                              |
| `todo_panic`        | `@panic("TODO...")`                                                   |
| `unsafe_cast`       | `@ptrCast`, `@alignCast` or `@intCast` without a `// SAFETY:` comment |

### Swift

`swiftlint` runs next to `swift_lint` and looks for likely bugs, without rules that need SourceKit.

## JVM and .NET

| Tool                 | Checks           | Not on |
| -------------------- | ---------------- | ------ |
| `google_java_format` | Format Java      |        |
| `pmd`, `spotbugs`    | Lint Java        |        |
| `javac`              | Typecheck Java   |        |
| `ktfmt`              | Format Kotlin    |        |
| `detekt`             | Lint Kotlin      |        |
| `kotlinc`            | Typecheck Kotlin |        |
| `scalafmt`           | Format Scala     |        |
| `scalafix`           | Lint Scala       |        |
| `scalac`             | Typecheck Scala  |        |
| `csharpier`          | Format C#        |        |
| `roslyn`             | Lint C#          |        |
| `csc`                | Typecheck C#     |        |
| `fantomas`           | Format F#        |        |
| `fsharplint`         | Lint F#          |        |
| `fsc`                | Typecheck F#     |        |

## Scripting languages

| Tool               | Checks                                                                                                  | Not on                            |
| ------------------ | ------------------------------------------------------------------------------------------------------- | --------------------------------- |
| `ruff`             | Format and lint Python and Jupyter. Skips notebooks in another language                                 |                                   |
| `pydoclint`        | Lint Python                                                                                             |                                   |
| `ty`               | Typecheck Python and Jupyter. Skips notebooks in another language, and accepts any import in a notebook |                                   |
| `rubocop`          | Format and lint Ruby                                                                                    |                                   |
| `sorbet`           | Typecheck Ruby                                                                                          | `windows_x86_64`, `windows_arm64` |
| `phpcs`            | Lint PHP                                                                                                |                                   |
| `phpstan`          | Typecheck PHP                                                                                           |                                   |
| `perltidy`         | Format Perl                                                                                             |                                   |
| `perlc`            | Typecheck Perl with `perl -c`                                                                           |                                   |
| `perlcritic`       | Lint Perl                                                                                               |                                   |
| `stylua`           | Format Lua                                                                                              |                                   |
| `selene`           | Lint Lua                                                                                                | `windows_arm64`                   |
| `luals`            | Typecheck Lua                                                                                           |                                   |
| `julia_format`     | Format Julia                                                                                            |                                   |
| `julialint`        | Lint Julia                                                                                              |                                   |
| `jet`              | Typecheck Julia                                                                                         |                                   |
| `mix_format`       | Format Elixir                                                                                           |                                   |
| `credo`            | Lint Elixir                                                                                             |                                   |
| `dialyzer`         | Typecheck Erlang and Elixir                                                                             |                                   |
| `erlfmt`           | Format Erlang                                                                                           |                                   |
| `elvis`            | Lint Erlang                                                                                             |                                   |
| `erlc`             | Typecheck Erlang                                                                                        |                                   |
| `elixirc`          | Typecheck Elixir                                                                                        |                                   |
| `ormolu`           | Format Haskell                                                                                          |                                   |
| `hlint`            | Lint Haskell                                                                                            |                                   |
| `weeder`           | Lint Haskell for unused code                                                                            |                                   |
| `ghc`              | Typecheck Haskell                                                                                       |                                   |
| `topiary`          | Format OCaml                                                                                            |                                   |
| `zanuda`           | Lint OCaml                                                                                              | `windows_x86_64`, `windows_arm64` |
| `ocaml`            | Typecheck OCaml                                                                                         |                                   |
| `dart`             | Format, lint and typecheck Dart                                                                         |                                   |
| `psscriptanalyzer` | Format and lint PowerShell                                                                              |                                   |
| `shfmt`            | Format shell                                                                                            |                                   |
| `shellcheck`       | Lint shell                                                                                              |                                   |
| `qmlformat`        | Format QML                                                                                              |                                   |
| `qmllint`          | Lint and typecheck QML                                                                                  |                                   |

### Ruby

`dx lint` skips `rubocop`'s `Layout` cops, which `dx format` checks.

### PHP

Each ignore comment needs a rule and a reason: `@phpstan-ignore return.type (why)`, comma-separated for several.

### Perl

`perlc` compiles each file with `perl -c`. **This runs code**: `BEGIN` blocks and `use` statements execute. It runs on a copy of the sources, with the network blocked where Bazel has a sandbox. Windows has no sandbox. See [the Perl README](https://github.com/devhusdk/rules_dx/blob/main/perl/README.md#type-check) to turn it off for one target.

`perlcritic` also fails on:

| Rule                         | Pattern                                                                                                  |
| ---------------------------- | -------------------------------------------------------------------------------------------------------- |
| `guard/reasonless_no_critic` | `## no critic (Policy)` with no reason. Add one: `## no critic (ProhibitNoStrict) # symbol table lookup` |
| `guard/warnings_not_fatal`   | `use warnings` without `FATAL => 'all'`                                                                  |

### Dart

| Rule                    | Pattern                                                              |
| ----------------------- | -------------------------------------------------------------------- |
| `guard/ignore_for_file` | `// ignore_for_file:`. Put `// ignore: <code>` on the line instead   |
| `guard/ignore_type`     | `// ignore: type=lint` or another `type=`. Name the diagnostic codes |

### PowerShell

`psscriptanalyzer` also fails on:

| Rule                           | Pattern                                                                                                                                                                                 |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `guard/script_preamble`        | A script that does not start with `Set-StrictMode -Version Latest` (or `3.0`) and `$ErrorActionPreference = 'Stop'`. Files that hold definitions or Pester blocks and nothing else pass |
| `guard/reasonless_suppression` | `SuppressMessageAttribute` without a `Justification`                                                                                                                                    |
| `guard/silenced_error`         | `-ErrorAction SilentlyContinue` or `Ignore` with no comment on the same line or the line above                                                                                          |

### Shell

`shellcheck` follows `source` into the `srcs` and `deps` scripts and reports findings as warnings. `shfmt` indents two spaces. Setting `simplify = true` turns `"\$PATH"` into `'$PATH'`, which `shellcheck` reports as `SC2016`. Quote associative array keys (`${given["a-b"]}`), or `dx format` reports them.

### Erlang

`erlc` needs a `-spec` on every exported function outside tests. For `leex` output, put `-compile(nowarn_missing_spec).` first in the `.xrl` `Erlang code.` section.

## Web

| Tool             | Checks                                                              | Not on |
| ---------------- | ------------------------------------------------------------------- | ------ |
| `biome`          | Format and lint JavaScript, TypeScript, JSON                        |        |
| `eslint`         | Lint Astro, JavaScript, JSX, MDX, Svelte, TSX, TypeScript, Vue      |        |
| `tsc`            | Typecheck Astro, JavaScript, JSX, MDX, Svelte, TSX, TypeScript, Vue |        |
| `prettier`       | Format Astro, CSS, SCSS, Less, HTML, Svelte, Vue, GraphQL, JSON5    |        |
| `stylelint`      | Lint CSS, SCSS, Less                                                |        |
| `graphql_eslint` | [Lint and typecheck GraphQL](#graphql)                              |        |
| `remark`         | Format MDX                                                          |        |
| `djlint`         | [Format](#templates) and lint HTML templates                        |        |

### Templates

`djlint` always lints HTML templates, but formats them only when you have a config (`djlint.toml`, `.djlint.toml`, `.djlintrc` or a `dx_tool_config`), because reformatting can change the page.

### Files your ESLint config leaves out

When your own ESLint config has no entry for a file type, `eslint` skips those files with a `not-checked` info finding. For `.mdx`, add `eslint-plugin-mdx`:

```js
import * as mdx from "eslint-plugin-mdx";

export default [mdx.flat];
```

### GraphQL

To check queries against your schema, name it in a `graphql_eslint` config with a workspace-relative path, and [bind the config](#change-a-rule) with the schema in `data`:

```json
{ "schema": "api/schema.graphql" }
```

Without a schema, lint runs only rules that need none, and typecheck gives a `not-checked` info finding.

## Config, data and build files

| Tool                         | Checks                                                                                                                         | Not on                            |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | --------------------------------- |
| `tombi`                      | Format and lint TOML                                                                                                           |                                   |
| `schema_check`               | [Check JSON, YAML and TOML against the schema a file names](#json-yaml-and-toml-schemas)                                       |                                   |
| `taplo`                      | Format and lint TOML                                                                                                           |                                   |
| `yamlfmt`                    | Format YAML, Ansible, Kubernetes manifests, GitHub workflows                                                                   |                                   |
| `yamllint`                   | Lint YAML                                                                                                                      |                                   |
| `xml_check`                  | Check XML is well-formed                                                                                                       |                                   |
| `prettier`                   | Format XML, Dockerfiles, Gherkin, PHP, Markdown, Avro, CloudFormation, Helm charts, API specs                                  |                                   |
| `sqlfluff`                   | Format and lint SQL                                                                                                            |                                   |
| `buildifier`                 | Format and lint Starlark                                                                                                       |                                   |
| `cmakelint`, `gersemi`       | Lint and format CMake                                                                                                          |                                   |
| `checkmake`, `mbake`         | Lint and format Make                                                                                                           |                                   |
| `docstrfmt`                  | Format reStructuredText                                                                                                        |                                   |
| `asciidoctor`                | Lint the structure of AsciiDoc                                                                                                 |                                   |
| `hadolint`                   | Lint Dockerfiles                                                                                                               |                                   |
| `actionlint`                 | Lint GitHub workflows                                                                                                          |                                   |
| `zizmor`                     | Lint GitHub workflows                                                                                                          |                                   |
| `ansible_lint`               | Lint Ansible                                                                                                                   |                                   |
| `kubeconform`                | Validate Kubernetes manifests                                                                                                  |                                   |
| `helm`                       | Lint Helm charts and validate rendered manifests                                                                               |                                   |
| `terraform`                  | Format and typecheck Terraform                                                                                                 |                                   |
| `tflint`                     | Lint Terraform                                                                                                                 |                                   |
| `bicep`                      | Format and lint Bicep                                                                                                          |                                   |
| `cfn_lint`                   | Lint CloudFormation                                                                                                            |                                   |
| `trivy_config`               | Lint Dockerfiles, Kubernetes, Helm charts, Terraform, CloudFormation and Bicep for misconfigurations                           |                                   |
| `trivy_image_config`         | Lint the config of an `oci_image` or `oci_image_from_binary` image                                                             |                                   |
| `container_structure_test`   | Typecheck an `oci_image` or `oci_image_from_binary` image against its `structure_tests`, without a container runtime           |                                   |
| `nixfmt`                     | Format Nix                                                                                                                     | `windows_x86_64`, `windows_arm64` |
| `deadnix`                    | Lint Nix                                                                                                                       | `windows_arm64`                   |
| `opa`                        | Format and typecheck Rego                                                                                                      |                                   |
| `regal`                      | Lint Rego                                                                                                                      |                                   |
| `cue`                        | Format and typecheck CUE                                                                                                       |                                   |
| `pkl`                        | Format and typecheck Pkl                                                                                                       |                                   |
| `pkl_lsp`                    | Lint Pkl                                                                                                                       |                                   |
| `jsonnetfmt`, `jsonnet_lint` | Format and lint Jsonnet                                                                                                        |                                   |
| `redocly`                    | Lint OpenAPI and AsyncAPI.                                                                                                     |                                   |
| `gplint`                     | Lint Gherkin                                                                                                                   |                                   |
| `notebook_outputs`           | Lint Jupyter notebooks for stored outputs                                                                                      |                                   |
| `ast_grep`                   | Flag lint suppressions such as `# noqa`, `// NOLINT` and `@SuppressWarnings`. See [Block lint suppressions](../../ast-grep.md) |                                   |
| `keep_sorted`                | Lint `keep-sorted` blocks in text                                                                                              |                                   |
| `typos`                      | Spell check source, config, docs and text, file names included                                                                 |                                   |

### Spelling

`typos` accepts US and UK spelling. To add words, copy the [shipped `typos.toml`](https://github.com/devhusdk/rules_dx/blob/main/core/quality/configs/typos/config.toml) to the workspace root. `--apply` fixes prose files (Markdown, reStructuredText, AsciiDoc, `.txt`); elsewhere it only reports.

### JSON, YAML and TOML schemas

`dx typecheck` checks a file against the JSON Schema it names, a file in your repo given by a relative path. Helm `templates/` are not checked.

These files are checked without naming a schema. A schema you name replaces the built-in one.

| File                                                                                                | Checked as            |
| --------------------------------------------------------------------------------------------------- | --------------------- |
| `action.yml`, `action.yaml` at the repository root or under `.github/actions/`                      | GitHub Actions action |
| `.github/dependabot.yml`, `.github/dependabot.yaml`                                                 | Dependabot settings   |
| `compose.yaml`, `compose.yml`, `docker-compose.yaml`, `docker-compose.yml`, and `.override.` copies | Compose file          |

Any other file that names no schema is not checked. Name one like this:

| File                | How it names a schema                                                                                |
| ------------------- | ---------------------------------------------------------------------------------------------------- |
| `*.json`, `*.jsonc` | `"$schema": "./service.schema.json"` in the top-level object                                         |
| `*.yaml`, `*.yml`   | `# yaml-language-server: $schema=./service.schema.json` above the document, or a top-level `$schema` |
| `*.toml`            | `#:schema ./service.schema.json` above the first key or table, or a top-level `"$schema"`            |

`dx generate --apply` adds the schema (and what it `$ref`s) to the library:

```starlark
load("@rules_dx//core:defs.bzl", "json_library")

json_library(
    name = "json_files",
    srcs = ["service.json"],
    schemas = ["service.schema.json"],
)
```

YAML and TOML libraries, the Ansible, API spec, CloudFormation, Helm and Kubernetes libraries, and JavaScript targets take `schemas` too. In targets you write, list `$ref` files yourself.

`dx generate` fails when a file names a local schema that does not exist. The error names both files. A schema that a build creates needs its label in `schemas`.

| Rule                           | Fix                                             |
| ------------------------------ | ----------------------------------------------- |
| `schema_check/schema-mismatch` | Change the file so it follows the schema.       |
| `schema_check/schema-missing`  | Add the file to `schemas`, or correct the path. |
| `schema_check/schema-remote`   | dx downloads no schema. Save a copy and add it. |
| `schema_check/schema-invalid`  | Correct the schema.                             |
| `schema_check/schema-unread`   | Name one schema, written as above.              |
| `schema_check/syntax`          | Correct the syntax of the file.                 |

A schema without `$schema` is read as draft 2019-09. Name draft 2020-12 for `prefixItems` or `$dynamicRef`, and draft 4 for `exclusiveMinimum: true`. To turn the check off, tag the target `no-typecheck`, or set `dx.tools(language = "json", typecheck = [])`.

### SQL

`sqlfluff` reads files as standard SQL, so database syntax gives `Unable to lex` or `Found unparsable section`. Set the dialect on the target (`dx generate` keeps it), or in the file name such as `users.mysql.sql`:

```starlark
sql_library(
    name = "sql",
    srcs = ["active_users.sql"],
    dialect = "postgresql",
)
```

A wrong value in a `dx build` lists the valid ones. A `dialect` in your `.sqlfluff` (SQLFluff names, such as `postgres`) covers files without one.

Files above 20 KB are skipped and fail `dx check`. To check them, run `dx config override sqlfluff`, add this, and commit `.sqlfluff` and `.dx/bazelrc`:

```ini
[sqlfluff]
large_file_skip_byte_limit = 0
```

### OpenAPI and AsyncAPI

When a spec is split with `$ref`, list every file it reaches in `refs` (`.yaml`, `.yml`, `.json`), or you get `api-spec-unresolved-ref`:

```starlark
api_spec_library(
    name = "api_spec",
    srcs = ["openapi.yaml"],
    refs = glob(["components/**/*.yaml"]),
)
```

### Rego

`opa` reads Rego v1. For policies written for OPA 0.x (v0), set `rego_version = 0` on the `rego_library` and `rego_test` targets:

```starlark
rego_library(
    name = "policy",
    srcs = ["policy.rego"],
    rego_version = 0,
)
```

`rego_test`, `opa fmt` and `opa check` then read the files as v0, and `regal` skips `use-contains`, `use-if` and `use-rego-v1`. `dx generate` adds the attribute where a source has a rule body without `if`, and never removes it. A v1 target can't depend on a v0 target. A v0 target can depend on a v1 one only if its files have `import rego.v1`. To move to v1 instead, run `opa fmt --write --v0-v1 <dir>` ([upgrade guide](https://www.openpolicyagent.org/docs/v0-upgrade)).

### Dockerfiles

Inline `# hadolint ignore=` is off in the shipped config. `hadolint` also fails on:

| Rule                      | Pattern                                                                                       |
| ------------------------- | --------------------------------------------------------------------------------------------- |
| `guard/reasonless_ignore` | `# hadolint ignore=` with no reason. Write `# hadolint ignore=DL3008 # apt pins drift weekly` |
| `guard/unpinned_image`    | `FROM` an image without an `@sha256:` digest. `scratch` and earlier build stages pass         |
| `guard/tls_off`           | `curl` or `wget` in `RUN` with certificate checks turned off                                  |

### Makefiles

`checkmake` also fails with `guard/syntax` on unbalanced `if`/`endif`, `define`/`endef`, `$(` or `${`. It does not run `make`.

### Kubernetes

Charts and YAML with top-level `apiVersion` and `kind` count as Kubernetes; `kubeconform` runs `-strict`. Manifests are validated once the target names a `kubernetes_schemas` target in `aspect_hints`. Chart files are only checked in a `helm_library`; `dx lint` names what it skipped.

### Terraform modules

`trivy_config` and `terraform` typecheck follow only local `./` or `../` module sources in the target; others get `dx/terraform-module-source`, so copy the module into your repo. Typecheck also reports `not-checked` when a provider is missing from `providers` or has no archive for your platform, or the module takes a provider from its caller.

### Pkl

`dx typecheck` evaluates each module; imported modules need their target in `deps` (`dx generate` adds it). An amending module needs a value for every property; in any other module, a value you forget gets no finding. Modules that import `https://`, `package://` or `@dependency/` are `not-checked`, since there is no network.

## Schema languages

| Tool         | Checks                                                                                                                      | Not on |
| ------------ | --------------------------------------------------------------------------------------------------------------------------- | ------ |
| `buf`        | Format, lint and typecheck (`buf build`) Protocol Buffers; [breaking changes](quality.md#breaking-protocol-buffers-changes) |        |
| `flatc`      | Lint and typecheck FlatBuffers                                                                                              |        |
| `capnp`      | Lint and typecheck Cap'n Proto                                                                                              |        |
| `thrift`     | Lint and typecheck Thrift                                                                                                   |        |
| `avro_tools` | Lint and typecheck Avro                                                                                                     |        |

### FlatBuffers

List included libraries in `deps`:

```starlark
load("@rules_dx//flatbuffers:defs.bzl", "flatbuffers_conform_test", "flatbuffers_library")

flatbuffers_library(
    name = "order",
    srcs = ["order.fbs"],
    deps = ["//item"],
)
```

To catch breaking changes against an older copy, add a test (with `root` and `baseline_root` when a library holds several schemas):

```starlark
flatbuffers_conform_test(
    name = "order_conform_test",
    baseline = "//api/v1:order",
    library = ":order",
)
```

### Cap'n Proto

List imported libraries in `deps`; `/capnp/` schemas need none. When schemas import each other by a path below a folder, such as `/mp/proxy.capnp` for `include/mp/proxy.capnp`, set `strip_import_prefix`:

```starlark
capnproto_library(
    name = "mp",
    srcs = ["proxy.capnp"],
    strip_import_prefix = "/include",
)
```

`/include` starts at the repo root, `include` at the package. `dx generate` adds it when an import that starts with `/` names a schema below that folder, and keeps a value you wrote. Imports and C++ `#include` lines then resolve by the shorter path. Import each schema one way, or lint can fail with `Duplicate ID`.

## Docs and markup

| Tool             | Checks                                                                                                    | Not on |
| ---------------- | --------------------------------------------------------------------------------------------------------- | ------ |
| `lychee`         | Check links in Markdown, MDX, reStructuredText, AsciiDoc and HTML. External links need `dx lint --online` |        |
| `markdown_check` | Lint Markdown                                                                                             |        |
| `vale`           | Lint prose in Markdown, AsciiDoc, reStructuredText                                                        |        |
| `typstyle`       | Format Typst                                                                                              |        |
| `tinymist`       | Lint Typst                                                                                                |        |
| `latexindent`    | Format LaTeX                                                                                              |        |
| `chktex`         | Lint LaTeX                                                                                                |        |

`vale` reads AsciiDoc only in an `asciidoc_library` and reStructuredText only in an `rst_library`. Its `Dx` style flags `TODO`, placeholders and filler words; turn off filler with `Dx.Filler = NO` under `[*]` in `.vale.ini`.

`lychee` checks links between repo files (other sites only with `dx lint --online`). A linked file must be in `srcs` or `links` of the target; `dx generate` fills `links`. For links starting with `/`, set the site root, or `root_dir` in `lychee.toml`:

```starlark
load("@rules_dx//core:defs.bzl", "html_library")

html_library(
    name = "html_files",
    srcs = ["index.html"],
    links = ["img/logo.svg"],
    site_root = "docs/site",
)
```

Vite and Angular apps also serve their `public/` folder at the site root. Name that folder in `public_dir`, and list the linked files in `links`:

```starlark
html_library(
    name = "html_files",
    srcs = ["index.html"],
    links = ["public/favicon.svg"],
    public_dir = "web/public",
    site_root = "web",
)
```

`dx generate` fills `site_root` and `public_dir` for a page in a `package.json` project with a `public/` folder, when the page links to the site root or into that folder.

It does not check `#` fragments, Sphinx roles and `toctree` entries, AsciiDoc attribute links or pages listed by JavaScript rules. It also skips relative links, other than `include`, in AsciiDoc files with no title or in Antora `pages` and `partials`. In pages `dx generate` marks as built by Sphinx or Javadoc, some links between built pages are not checked.
