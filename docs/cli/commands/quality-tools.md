# Quality tools

This page helps you find which tools check your files, change a rule and swap in your own build of a tool.

[`dx lint`, `dx typecheck` and `dx format`](quality.md) run these tools. To change a ruff or biome rule, edit the `ruff.toml` or `biome.json` that dx wrote in the workspace root:

```toml
extend = ".cache/dx/config/ruff/base.toml"
line-length = 120
```

Run `dx lint` again. See [Root files](config.md#root-files).

For another tool, start from a copy of the config that rules_dx ships:

```sh
dx config override taplo
```

This writes `.taplo.toml` in the workspace root. Edit it and run `dx lint` again.

Every tool runs by default for each language it supports, except the few that [Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists with the reason. To pick others, see [Choose tools](quality.md#choose-tools).

## Change a rule

rules_dx ships a strict config for many tools. The [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files) names the file each tool reads and says which tools have a config you can copy. The shipped configs are in [`core/quality/configs`](https://github.com/devhusdk/rules_dx/tree/main/core/quality/configs), one directory per tool. Read them to see which rules are on.

You can change a tool's config in four ways:

- **Root file.** Put the tool's own config file, such as `ruff.toml` or `.rubocop.yml`, at the workspace root. dx uses it for every target, instead of the config it ships. See [RuboCop config](config.md#rubocop-config), [PHPStan config](config.md#phpstan-config), [detekt config](config.md#detekt-config), [Stylelint suppressions](config.md#stylelint-suppressions), [ansible-lint config](config.md#ansible-lint-config), [Redocly config](config.md#redocly-config) and [configs you copy](config.md#configs-you-copy) for what those files may hold. For some tools, `dx config override <tool>` writes the file for you. The config table lists them. It fails when the file already exists.
- **Subfolder.** For ruff, biome and clippy, put the config file in a folder. It applies to the files below it and replaces the root file there. A `biome.json` in a folder [needs `"root": false`](config.md#config-in-a-subfolder). Bicep also reads the `bicepconfig.json` nearest above each file.
- **One target.** Wrap a config file in a `dx_tool_config` and list it in the `aspect_hints` of the target. Bazel passes `aspect_hints` on to the checks that run on that target.
- **Every target, from any path.** Set `--@rules_dx//config:config_<tool>` in `.bazelrc` to a `dx_tool_config`. A `workspace_policy` you wrote yourself ignores this flag unless it sets `shipped_bases` or extends the default policy.

```starlark
load("@rules_dx//core:defs.bzl", "dx_tool_config")

dx_tool_config(
    name = "ruff_config",
    src = "ruff.toml",
    tool = "ruff",
)
```

When a tool's own config file is in the workspace root, dx does not read it and no flag in `.bazelrc` binds a config for that tool, every dx command that updates `.dx` prints a warning. It names the file and the flag to set:

```text
dx: warning: dx check does not read .globalconfig for roslyn; wrap it in a dx_tool_config and set --@rules_dx//config:config_roslyn in .bazelrc
```

To use that file, add a `dx_tool_config` for it to `BUILD.bazel` in the root, then point the flag at it in `.bazelrc`:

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

dx prints no warning when `.bazelrc` sets your own `--@rules_dx//config:workspace` policy, because dx cannot tell which configs that policy binds.

A `dx_tool_config` does not check the file in its `src`. `dx generate` lists that file in a library, such as a `toml_library`. If you do not use `dx generate`, list it yourself.

To skip a check for one target, add the tag `no-lint`, `no-format` or `no-typecheck`.

## Tool config files

Some tools have limits on what your config may say:

- `ruff` resolves `src`, `exclude` and `per-file-ignores` against the directory of the config file.
- The file that `extend` names in a `ruff.toml`, the files that `extends` names in a `biome.json`, the `StylesPath` of a `.vale.ini`, the files that `inherit_from` names in a `.rubocop.yml`, and the files that a `phpstan.neon` names, must be inside the repo. They may also name the base under `.cache/dx/config/`. When one is missing, that tool fails and names the path.
- `buf.yaml` may not list `deps`, or use YAML merge keys or tags, because dx runs `buf` offline. Declare imported protos in the `deps` of your `protobuf_library`.
- `buf.yaml` in the workspace root may not name a module folder, such as `path: proto`. `dx lint` and `dx typecheck` then stop with `no .proto files were targeted`. See [A buf module in a folder](#a-buf-module-in-a-folder).
- The `regal` config may not set `capabilities.from.url`, or use YAML merge keys or tags. `capabilities.from.file` must be a relative path without `..`. You can also pin `capabilities.from.engine` and `version`.
- `sqlfluff` ignores inline `noqa` comments.
- `spotbugs` uses your config as an exclude filter and then reports low-confidence findings too.

### A buf module in a folder

When your `.proto` files are in a folder such as `proto/`, and your `protobuf_library` has that folder as `strip_import_prefix`, keep `buf.yaml` in the folder instead of the workspace root. Leave out `modules`:

```yaml
---
version: v2
lint:
  use:
    - STANDARD
    - COMMENT_MESSAGE
```

Add a `dx_tool_config` to `proto/BUILD.bazel`:

```starlark
load("@rules_dx//core:defs.bzl", "dx_tool_config")

dx_tool_config(
    name = "buf_config",
    src = "buf.yaml",
    tool = "buf",
)
```

Name it in `.bazelrc`:

```text
build --@rules_dx//config:config_buf=//proto:buf_config
```

Then run `dx generate --apply`. To run `buf` itself with the same rules, give it the folder: `buf lint proto`.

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

Findings keep the tool's name. To use your build on every run, set the flag in `.bazelrc`.

- The flag is `tool_<name>` for most tools. `errcheck`, `govet` and `staticcheck` share `tool_golint`. `trivy_config` and `trivy_image_config` share `tool_trivy`. `avro_tools` uses `tool_avro`.
- Compilers and other tools that come from a Bazel toolchain, such as `clippy`, have no flag. Change the toolchain instead.
- A flag that names any other kind of target fails and tells you how to wrap it.
- `@rules_dx//config:tool_<name>_default` is the build that rules_dx uses by default.
- Bazel downloads a tool the first time a check needs it.
- `bazel query 'deps(//...)'` downloads only the tools that your own rules depend on, such as OPA for `rego_test`, `flatc` for FlatBuffers code and Helm for `helm_chart_deploy`.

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
| `flang`                            | Typecheck Fortran                                                            | `windows_x86_64`, `windows_arm64`                                   |
| `swift_format`                     | Format Swift                                                                 |                                                                     |
| `swift_lint`, `swiftlint`          | Lint Swift                                                                   |                                                                     |
| `swiftc`                           | Typecheck Swift                                                              |                                                                     |

### C, C++, CUDA and Objective-C

- `clang_syntax` and `nvcc_syntax` rerun your compile commands without writing objects. `nvcc_syntax` still compiles the device code, so it is slow. To turn one off, set `typecheck = []` for `cc` or `cuda` in a [`dx.tools` tag](config.md#dxtools).
- `nvcc_syntax` skips a `cuda_library` with only headers. It checks them through the sources that include them.
- For a library with only headers, `clang_syntax` parses each header on its own. In other libraries it checks headers through the sources that include them. A library with only `.inc`, `.inl`, `.ipp` or `.tcc` files is skipped with a note, because those files need not parse on their own.
- `clang_tidy` reports findings only in the file it checks: each source, or each header of a library with only headers. A compile error in an included header still fails.
- `clang_tidy` fails on a compiler flag it can't model and names the flag.

### Rust

- `clippy` turns warnings into errors. Tests skip some lints, such as `unwrap_used`.
- `#[allow]` is a finding. Use `#[expect(<lint>, reason = "...")]`.
- A crate uses the nearest `clippy.toml` or `.clippy.toml`, in the folder of its root source file, such as `src/lib.rs`, or one above it. Your editor uses the same file. Files do not merge, and `.clippy.toml` wins in a folder with both. Test targets use only the file at the workspace root.
- To give one target another file, set `clippy_config` on it.
- `unsafe` code is a finding. Set `allow_unsafe_code = True` on the target that needs it, and write a `// SAFETY:` comment on each `unsafe` block. It can't be combined with `lint_config`.

### Go

- `errcheck` also reports `_ = f()` and unchecked type assertions such as `v.(string)`.
- `govet` runs two checks of dx's own. `exitdefer` warns about `os.Exit` or `log.Fatal` after a `defer` in the same block, because the deferred call never runs. `insecuretls` reports `InsecureSkipVerify: true` and `ssh.InsecureIgnoreHostKey()` outside test files, as an error. It accepts `InsecureSkipVerify` in a file that sets `VerifyConnection` or `VerifyPeerCertificate`.
- `//lint:ignore` needs a reason after the rule.
- `modfmt` runs on the `go_module` family.

### Zig

`zig_ast_check` also fails on these patterns:

| Rule                | Pattern                                                               |
| ------------------- | --------------------------------------------------------------------- |
| `catch_unreachable` | `catch unreachable`                                                   |
| `empty_catch`       | `catch {}`                                                            |
| `debug_print`       | `std.debug.print` outside a `test` block                              |
| `todo_panic`        | `@panic("TODO...")`                                                   |
| `unsafe_cast`       | `@ptrCast`, `@alignCast` or `@intCast` without a `// SAFETY:` comment |

### Swift

`swiftlint` runs next to `swift_lint` and looks for likely bugs. Rules that need SourceKit do not run.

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
| `weeder`           | Lint Haskell for unused code                                                                            | `windows_arm64`                   |
| `ghc`              | Typecheck Haskell                                                                                       | `windows_arm64`                   |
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

`dx lint` skips the `Layout` cops of `rubocop`, because `dx format` checks them.

### PHP

`phpstan` needs a rule and a reason in each ignore comment: `@phpstan-ignore return.type (why)`. For more findings on one line, list each with its own reason: `@phpstan-ignore argument.type (why), return.type (why)`.

### Perl

`perlcritic` also fails on these patterns:

| Rule                         | Pattern                                                                                                  |
| ---------------------------- | -------------------------------------------------------------------------------------------------------- |
| `guard/reasonless_no_critic` | `## no critic (Policy)` with no reason. Add one: `## no critic (ProhibitNoStrict) # symbol table lookup` |
| `guard/warnings_not_fatal`   | `use warnings` without `FATAL => 'all'`. Write `use warnings FATAL => 'all';`                            |

### Dart

The lint check of `dart` also fails on these comments:

| Rule                    | Pattern                                                              |
| ----------------------- | -------------------------------------------------------------------- |
| `guard/ignore_for_file` | `// ignore_for_file:`. Put `// ignore: <code>` on the line instead   |
| `guard/ignore_type`     | `// ignore: type=lint` or another `type=`. Name the diagnostic codes |

### PowerShell

`psscriptanalyzer` also fails on these patterns:

| Rule                           | Pattern                                                                                                                                                                                 |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `guard/script_preamble`        | A script that does not start with `Set-StrictMode -Version Latest` (or `3.0`) and `$ErrorActionPreference = 'Stop'`. Files that hold definitions or Pester blocks and nothing else pass |
| `guard/reasonless_suppression` | `SuppressMessageAttribute` without a `Justification`                                                                                                                                    |
| `guard/silenced_error`         | `-ErrorAction SilentlyContinue` or `-ErrorAction Ignore` with no comment on the same line or the line above                                                                             |

### Shell

- `shellcheck` follows `source` lines into the scripts of `srcs` and `deps`, and reports its findings as warnings.
- `shfmt` indents with two spaces. To simplify code too, set `simplify = true` in your own config. It then writes `"\$PATH"` as `'$PATH'`, which `shellcheck` reports as `SC2016`.
- Put the key of an associative array in quotes, as in `${given["a-b"]}`. `shfmt` reads an unquoted `a-b` as a subtraction and would write `a - b`, which is another key. `dx format` reports such a key and leaves the file as it is. For an indexed array that the file does not declare, write `${list[i - 1]}` with the spaces. With `minify = true` in your own config, write `${list[i-1]}` without them.

### Erlang

With warnings as errors on, `erlc` needs a `-spec` on every exported function outside tests. Functions that `leex` generates have none, so put `-compile(nowarn_missing_spec).` first in the `Erlang code.` section of the `.xrl` file. To turn warnings as errors off, set `warnings_as_errors = False` on the target.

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

`djlint` always lints HTML templates. It formats them only when you have a config for it, because reformatting a template can change what the page shows.

To turn formatting on, add a `djlint.toml`, `.djlint.toml` or `.djlintrc` at the workspace root, or wrap a config in a `dx_tool_config`. `dx init` writes a `djlint.toml` for a new workspace that has no templates yet.

### Files your ESLint config leaves out

When your own ESLint config has no entry for a file type, such as `.ts` or `.vue`, `eslint` does not check those files. Each gets an `info` finding, `not-checked`, that does not fail the run. Files your config ignores are skipped. To check `.mdx` files, add the config of `eslint-plugin-mdx` to yours:

```js
import * as mdx from "eslint-plugin-mdx";

export default [mdx.flat];
```

### GraphQL

`graphql_eslint` runs in the lint and typecheck checks. The shipped config names no schema, so the lint check runs only the rules that need none, such as naming and duplicate fields. A file with type definitions gets the schema rules, and any other file gets the operation rules.

To check queries against your schema, name it in a `graphql_eslint` config, with a path from the workspace root:

```json
{ "schema": "api/schema.graphql" }
```

[Bind the config](#change-a-rule) with a `dx_tool_config` that lists the schema in `data`. The rules that need a schema then run too. The typecheck of `graphql_eslint` checks the schema and your queries against it. Without a schema it checks nothing, and each file gets an `info` finding, `not-checked`, that does not fail the run.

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

`typos` accepts US and UK spelling. Add your own words to `typos.toml` at the workspace root. That file replaces the [shipped one](https://github.com/devhusdk/rules_dx/blob/main/core/quality/configs/typos/config.toml), so start from a copy of it. `typos` does not check its own config, which has to quote the words it lists. `--apply` fixes the spelling in Markdown, reStructuredText, AsciiDoc and `.txt` files. In all other files, and in file names, a misspelled word can be a name that another file uses, so `typos` only reports it.

### JSON, YAML and TOML schemas

`dx typecheck` checks a file against the JSON Schema it names. A file that names none is not checked.

| File                | How it names a schema                                                                                    |
| ------------------- | -------------------------------------------------------------------------------------------------------- |
| `*.json`, `*.jsonc` | `"$schema": "./service.schema.json"` in the top-level object                                             |
| `*.yaml`, `*.yml`   | `# yaml-language-server: $schema=./service.schema.json` above the document, or a top-level `$schema` key |
| `*.toml`            | `#:schema ./service.schema.json` above the first key or table, or a top-level `"$schema"` key            |

Files under the `templates/` directory of a Helm chart are not checked, because they are not YAML until Helm renders them.

A file that names a schema by a web address gets a warning, because dx downloads no schema.

The schema is a file of your repo, named by its path relative to the file. `dx generate --apply` lists both in one library target:

```starlark
load("@rules_dx//core:defs.bzl", "json_library", "toml_library", "yaml_library")

json_library(
    name = "json_files",
    srcs = ["service.json"],
    schemas = ["service.schema.json"],
)

toml_library(
    name = "toml_files",
    srcs = ["service.toml"],
    schemas = ["service.schema.json"],
)

yaml_library(
    name = "yaml_files",
    srcs = ["service.yaml"],
    schemas = ["service.schema.json"],
)
```

`ansible_library`, `api_spec_library`, `cloudformation_library`, `helm_library` and `kubernetes_library` take `schemas` too. So do `javascript_library` and `javascript_binary`, for the `*.json` and `*.jsonc` files in their `srcs`.

When the schema is in another package, `dx generate` adds a public `filegroup` named `schema_linked_files` to that package and lists it in `schemas`, such as `//config:schema_linked_files`.

`dx generate` lists every file the schema refers to with `$ref` as well. In a target you write yourself, list them too.

| Rule                           | Fix                                                                                                                     |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| `schema_check/schema-mismatch` | Change the file so it follows the schema.                                                                               |
| `schema_check/schema-missing`  | Add the file to `schemas`, or correct the path.                                                                         |
| `schema_check/schema-remote`   | dx downloads no schema. Save a copy next to the file, name it with the line the finding shows, and add it to `schemas`. |
| `schema_check/schema-invalid`  | Correct the schema, which is not a usable JSON Schema.                                                                  |
| `schema_check/schema-unread`   | Name one schema, written exactly as the table above shows.                                                              |
| `schema_check/syntax`          | Correct the syntax of the file.                                                                                         |

A schema that names a JSON Schema draft in `$schema` is checked against that draft.

A schema without `$schema` is read as draft 2019-09. Name draft 2020-12 to use `prefixItems` or `$dynamicRef`, and draft 4 to use `exclusiveMinimum: true`.

Every `format` that the draft defines is checked, and so are `semver` and `semver-requirement`.

To turn the check off for one target, give it the tag `no-typecheck`. For one language, set this in `MODULE.bazel`:

```starlark
dx.tools(language = "json", typecheck = [])
```

### SQL

`dx generate` writes one `sql_library` per directory. It does not know which database you use, so `sqlfluff` reads the files as standard SQL. Syntax of one database, such as `ON CONFLICT` in PostgreSQL, is then an `Unable to lex` or `Found unparsable section` error. Set `dialect` on the target in its `BUILD.bazel`, and `dx generate` keeps it:

```starlark
sql_library(
    name = "sql",
    srcs = ["active_users.sql"],
    dialect = "postgresql",
)
```

For the names you can use, set a wrong one, such as `dialect = "postgres"`, and run `dx build`. The error lists them all: `invalid value in 'dialect' attribute: has to be one of ...`. You can also put the dialect in a file name, such as `users.mysql.sql`. When the target sets a `dialect` too, both must be the same.

`sqlfluff` skips a file above 20 KB, and `dx check` then fails. To check such files, copy the shipped config to `.sqlfluff` in the workspace root:

```sh
dx config override sqlfluff
```

Then add this line under `[sqlfluff]`, and commit `.sqlfluff` and `.dx/bazelrc`:

```ini
[sqlfluff]
large_file_skip_byte_limit = 0
```

### OpenAPI and AsyncAPI

`dx generate` lists a YAML spec in the `srcs` of an `api_spec_library`. When the spec is split over files with `$ref`, list the other files in `refs` yourself, and `dx generate` keeps them:

```starlark
api_spec_library(
    name = "api_spec",
    srcs = ["openapi.yaml"],
    refs = glob(["components/**/*.yaml"]),
)
```

List every file that the spec reaches, also through another file. `refs` takes `.yaml`, `.yml` and `.json` files. A `$ref` to a file that is not listed, or of another type, is reported as `api-spec-unresolved-ref`, and `redocly` does not check the spec until you fix it.

### Rego

`opa` reads policies as Rego v1. A policy for OPA 0.x (Rego v0) then fails format, typecheck and its tests with `` `if` keyword is required before rule body ``. Convert the policies with [OPA](https://www.openpolicyagent.org/docs/v0-upgrade):

```sh
opa fmt --write --v0-v1 policy
```

To run the tests of policies that must stay v0, set `args` on each test in its `BUILD.bazel`. `dx generate` keeps it. Turn off the format and typecheck of their targets with the tags `no-format` and `no-typecheck`:

```starlark
rego_test(
    name = "authz_test",
    srcs = ["authz_test.rego"],
    args = ["--v0-compatible"],
    tags = [
        "no-format",
        "no-typecheck",
    ],
    deps = [":policy"],
)
```

### Dockerfiles

The shipped `hadolint` config turns inline ignores off, so `# hadolint ignore=` does not silence a finding. `hadolint` also fails on these patterns:

| Rule                      | Pattern                                                                                                                          |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `guard/reasonless_ignore` | `# hadolint ignore=` with no reason. If your own config allows ignores, write `# hadolint ignore=DL3008 # apt pins drift weekly` |
| `guard/unpinned_image`    | `FROM` an image without an `@sha256:` digest. `scratch` and earlier build stages pass                                            |
| `guard/tls_off`           | `curl` or `wget` in `RUN` with certificate checks turned off                                                                     |

### Makefiles

`checkmake` also fails with `guard/syntax` on files that GNU make cannot read:

- an `if` directive without `endif`, or an `else` or `endif` without its `if`
- a `define` without `endef`, or an `endef` without its `define`
- a `$(` or `${` that nothing closes

It does not run `make`, so it does not find other errors, such as a missing separator. In an Automake file and in a file where it cannot tell a recipe line from a directive, it checks only `$(` and `${`.

### Kubernetes

The Kubernetes tools run on charts and on YAML files with top-level `apiVersion` and `kind` keys. `kubeconform` runs with `-strict`, so duplicate keys fail.

Manifests and rendered charts are checked against schemas once the target names a `kubernetes_schemas` target in `aspect_hints`. Without one, `helm` still lints and renders the chart, and `dx lint` prints which files `kubeconform` skipped.

`helm` and `trivy_config` check chart files only in a `helm_library`. In any other target `dx lint` prints which chart files they skipped.

### Terraform modules

`trivy_config` and `terraform` typecheck follow local modules only. A `module` whose `source` is not a plain `./` or `../` path to files of the target gets a `dx/terraform-module-source` error, and the tools skip its directory. Copy the module into your repo and point `source` at it.

A problem in a file of a dependency shows up on one of your files and names the other file.

`terraform` typecheck reads only the `providers` of the target. [`dx generate`](generate.md#files-that-are-only-checked) adds those that `terraform.lock.json` has. In these cases it checks nothing and gives an `info` finding, `not-checked`, that does not fail the run:

- A provider is missing from `providers`.
- `terraform.lock.json` has no archive of a provider for your platform.
- The module takes a provider configuration from its caller, with `configuration_aliases`. The typecheck of the caller covers it.

### Pkl

`dx typecheck` evaluates each module. A module that names another one in `import`, `amends` or `extends` needs the target of that module in `deps`. [`dx generate`](generate.md#files-that-are-only-checked) adds it.

- In a module that amends another one, each property needs a value.
- Any other module can leave a typed property without a value, for the modules that amend it. The properties with a value are checked. A value you forgot in such a module gets no finding.
- A module that imports or reads `https://`, `package://` or `@dependency/` gets an `info` finding, `not-checked`, because dx evaluates without the network. It does not fail the run.

## Schema languages

| Tool         | Checks                                                                                                                      | Not on |
| ------------ | --------------------------------------------------------------------------------------------------------------------------- | ------ |
| `buf`        | Format, lint and typecheck (`buf build`) Protocol Buffers; [breaking changes](quality.md#breaking-protocol-buffers-changes) |        |
| `flatc`      | Lint and typecheck FlatBuffers                                                                                              |        |
| `capnp`      | Lint and typecheck Cap'n Proto                                                                                              |        |
| `thrift`     | Lint and typecheck Thrift                                                                                                   |        |
| `avro_tools` | Lint and typecheck Avro                                                                                                     |        |

### FlatBuffers

`flatc` lints each `flatbuffers_library`:

```starlark
load("@rules_dx//flatbuffers:defs.bzl", "flatbuffers_library")

flatbuffers_library(
    name = "order",
    srcs = ["order.fbs"],
    deps = ["//item"],
)
```

List the libraries that your schemas include in `deps`. Otherwise the lint fails with `include '<path>' is outside the declared inputs of <schema>`.

To catch breaking changes, compare a library with an older copy:

```starlark
load("@rules_dx//flatbuffers:defs.bzl", "flatbuffers_conform_test")

flatbuffers_conform_test(
    name = "order_conform_test",
    baseline = "//api/v1:order",
    library = ":order",
)
```

`bazel test` then fails on a breaking change and prints the message from `flatc`. Set `root` and `baseline_root` when a library holds more than one schema.

### Cap'n Proto

`capnp` lints each `capnproto_library`:

```starlark
load("@rules_dx//capnproto:defs.bzl", "capnproto_library")

capnproto_library(
    name = "order",
    srcs = ["order.capnp"],
    deps = ["//item"],
)
```

List the libraries that your schemas import in `deps`. The schemas in `/capnp/`, such as `/capnp/c++.capnp`, need no dep.

An import that starts with `/` starts at the repository root. When your schemas import each other by the path below a folder, such as `/mp/proxy.capnp` for `include/mp/proxy.capnp`, set that folder as `strip_import_prefix`:

```starlark
capnproto_library(
    name = "mp",
    srcs = ["proxy.capnp"],
    strip_import_prefix = "/include",
)
```

- `/include` starts at the repository root, and `include` at the package. Every schema in `srcs` must be below the folder.
- The generated code uses the same path. C++ includes `mp/proxy.capnp.h`.
- `dx generate` keeps the value, but does not find the library by the shorter path. Name the library in the root `BUILD.bazel` or in that of the importing package: `# gazelle:resolve capnproto /mp/proxy.capnp //include/mp`. For C++ code, name the `capnproto_cc_library`: `# gazelle:resolve cc mp/proxy.capnp.h //include/mp:mp_cc`.
- Two libraries with the same import path fail the build of a target that needs both.
- In such a library, import each schema of the same folder in one way. If one file imports `types.capnp` and another imports `/mp/types.capnp`, the lint can fail with `Duplicate ID`.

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

`vale` reads AsciiDoc only in an `asciidoc_library` and reStructuredText only in an `rst_library`. In any other target `dx lint` prints which files it skipped.

`lychee` never uses the network in `dx lint` and `dx check`: it checks links to files in the repository and leaves out links to other sites. The file a page links to must be in `srcs` or `links` of the same target. [`dx generate`](generate.md#files-that-are-only-checked) fills `links`.

A link in any page but Markdown that starts with `/`, such as `/img/logo.svg`, is relative to the root of the site. Name that folder in the library that lists the page, as a path from the workspace root:

```starlark
load("@rules_dx//core:defs.bzl", "html_library")

html_library(
    name = "html_files",
    srcs = ["index.html"],
    links = ["img/logo.svg"],
    site_root = "docs/site",
)
```

`dx generate` keeps the `site_root` you write. You can also set `root_dir = "docs/site"` in `lychee.toml`, for every page that uses this config. Without either, `dx lint` prints an `info` finding, `no-site-root`, for each such link. It does not fail the run. In Markdown such a link is relative to the workspace root, unless the `markdown_library` sets `site_root`.

`lychee` skips a page that a JavaScript rule lists, such as the `html` of a `javascript_web_app`, because these rules have no `links`. `dx lint` prints which pages it skipped.

In reStructuredText and AsciiDoc, `lychee` checks links, images and included files. A link to `install.html` or `install` is also right when `install.rst` or `install.adoc` exists. If you set `fallback_extensions` in `lychee.toml`, your list is used instead. `lychee` does not check:

- links that depend on a tool: Sphinx roles and `toctree` entries, and AsciiDoc links with an attribute such as `{url}`
- `#` fragments
- in an AsciiDoc file without a document title, or in an Antora `pages` or `partials` folder: relative links other than `include`

Some links work only in the built docs, not in the repository. `lychee` reports them as `File not found`. Examples are a MyST link to a page without its extension, such as `[the guide](guide)`, a MyST link to a Python object, and the links in a Javadoc `overview.html`. Run `dx config override lychee`, and add a pattern for each to `exclude` in the `lychee.toml` it writes:

```toml
exclude = [
  "^file:.*/%7B[^/]*%7D$",
  "^file:.*/docs/guide$",
  '^file:.*/docs/demo\.[^/]*$',
  "^file:.*/src/main/javadoc/",
]
```

A pattern matches the full address of the file that the link points to. Keep the first pattern, which dx ships for MDX. Keep your patterns narrow: `lychee` no longer reports a broken link that matches one. Then run `dx generate --apply`, so dx also checks the new `lychee.toml`.

In the shipped `vale` config, findings of the `Dx` style are errors and a repeated word is a warning. The `Dx` style reports markers such as `TODO` and placeholders. It also reports filler words such as `leverage`. To turn that off, add `Dx.Filler = NO` below `[*]` in `.vale.ini`.
