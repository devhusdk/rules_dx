# Lint, typecheck and format

Use these commands to find and fix code problems before review.

```sh
dx lint
dx typecheck
dx format
```

`lint` runs linters, `typecheck` runs type checkers or compilers in check mode, and `format` checks formatting. They change nothing until you add `--apply`:

```sh
dx format --apply
dx lint --apply //apps/web/...
dx lint --diff cli/src/main.rs
dx lint --hosts=windows_x86_64,macos_arm64 //cli/...
dx typecheck --fail-on error --report sarif=types.sarif //cli/...
```

The tools depend on the languages in your repo. See [Quality tools](quality-tools.md) for the list and how to change a rule, or [choose other tools](#choose-tools).

## Usage

```text
dx lint [--offline] [--apply] [--diff] [--unsafe] [--online] [--hosts <host,...>] [--here] [scope ...] [-- bazel-options ...]
dx typecheck [--offline] [--apply] [--diff] [--here] [scope ...] [-- bazel-options ...]
dx format [--offline] [--apply] [--diff] [--here] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                             | What it does                                                                                                                                                                 |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--apply`                        | Write the fixes.                                                                                                                                                             |
| `--diff`                         | Print the fixes as a patch. Not with `--output json`.                                                                                                                        |
| `--offline`                      | Use only what earlier runs downloaded ([`dx fetch`](fetch.md) doesn't get quality tools).                                                                                    |
| `--here`                         | Use the current directory tree. Not with scopes.                                                                                                                             |
| `--fail-on info\|warning\|error` | Fail at this severity or above. Default `warning`.                                                                                                                           |
| `--report sarif=<dest>`          | `lint` and `typecheck`. Repeatable, `-` is stdout.                                                                                                                           |
| `--unsafe`                       | `lint`: include fixes a tool marks unsafe. Needs `--apply` or `--diff`.                                                                                                      |
| `--online`                       | `lint`: also check external links. Not with `--offline`. In AsciiDoc and reStructuredText only full URLs are checked. When the link check cannot run, the command exits `1`. |
| `--hosts <host,...>`             | `lint`: [lint for other hosts](#lint-for-other-hosts). Repeatable. Not with `--apply` or `--diff`.                                                                           |
| `--max-findings <n>`             | Findings per tool in JSON. Default `50`, `0` for all.                                                                                                                        |
| `--include-edits`                | Add full edits to JSON `change` events. Needs `--output json`.                                                                                                               |

The [shared](README.md#shared-flags) and [global flags](README.md#global-flags) work too.

## Scopes

A scope is a target label such as `//cli:dx`, a pattern such as `//cli/...`, a file or a directory. The default is `//...`. See [Scope defaults](scope-defaults.md).

- A file checks the targets in its package that use it, tests included, and reports all their findings; `--apply` fixes all of them too. A file no target uses exits `2`.
- A file nothing checks gets a `files_unchecked` warning. [`dx check`](check.md#scopes) fails on it.
- Only dx rules are checked. A `py_library` from `@rules_python` or your own rule gets a `targets_skipped` note; list the file in a dx target to check it.
- Targets that don't fit your platform are skipped. Patterns also skip targets tagged `manual`; name one to check it.
- Tag a target `no-format`, `no-lint` or `no-typecheck` to turn that command off. A `dx-has-checks` target runs its own checks, such as `mylib.lint`, and without one (or a `no-` tag) fails with `invalid_config`.

## Output

```text
path:line:column: severity: message [tool/rule]
```

A repeated finding prints once with a count, such as `(x3)`. A summary on stderr tells you how many files need changes and the `--apply` command. `--apply` lists each file it wrote. `dx lint --apply` also applies the fixes that its own fixes make possible, in up to three more rounds.

With `--output json`, you get `command_started`, then `diagnostic` events (`tool`, `rule`, `severity`, `message`, `count`, `origins`) and `change` events, then `command_finished`. A change's `effect` is `proposed`, `applied` or `refused`, and a refused one has a `reason`: `stale_source`, `unreadable_source`, `invalid_edits`, `write_failed` (with `error`), `outside_workspace`, `incomplete_collection`, `breaks_build`, `conflicting_digests` or `conflicting_candidates`. Notices include `changes_proposed`, `tool_skipped`, `findings_truncated`, `unreadable_file` and `fix_deferred`. When `dx lint` or `dx check` finds no default branch or merge base, a `files_unchecked` notice says it checked the working tree only.

Severities are `info`, `warning` and `error`.

## Reports

`lint` and `typecheck` write `sarif`; `format` has no report. Relative paths start at the workspace root, and `sarif=-` moves findings to stderr. See [Reports](README.md#reports).

## Exit codes

| Code         | Meaning                                                                                           |
| ------------ | ------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                          |
| `1`          | A finding at or above `--fail-on`, a file needs changes, a fix wasn't applied, or incomplete run. |
| `2`          | Usage or scope error.                                                                             |
| `36`         | `git` or `buf` could not run, or dx could not read a path or write temporary files.               |
| Bazel's code | Bazel failed.                                                                                     |

See [Exit codes](README.md#exit-codes) for the shared ones.

## When a fix is not written

- A target doesn't build (`incomplete_results`): no fixes are written. Fix the build.
- Fixes or formatters disagree about a file (`Conflict:`). For formatters, set one version in the config, such as `runner.dialect` in `.scalafmt.conf`.
- One tool fixes a line two ways in two targets, and one target found everything the others did and more. `--apply` writes that target's fix, warns `fix_deferred` and exits `1`. Run it again for the rest.
- A lint fix breaks the build (`verification_failed`): dx retries the fixes of those files one rule at a time, keeps the rules that still build, and names the rules it left out. It tries up to 8 rules. Fix the findings that are left by hand. Only targets in your scope are rebuilt, so other targets can still break.
- Two tools keep undoing each other (`not_converged`).
- The file changed while dx ran (run again), or links outside the workspace.

## Silence one finding

Use the tool's own comment and [give a reason](../../ast-grep.md#give-a-reason):

| Tool                               | Form                                                                |
| ---------------------------------- | ------------------------------------------------------------------- |
| `pydoclint`, `ruff`                | `# noqa: <code> <reason>`                                           |
| `ty`                               | `# ty: ignore[<rule>] <reason>`                                     |
| `clippy`                           | `#[expect(clippy::<lint>, reason = "...")]` (`#[allow]` is flagged) |
| `biome`                            | `// biome-ignore <rule>: <reason>`                                  |
| `errcheck`, `govet`, `staticcheck` | `//lint:ignore <rule> <reason>` on the line above                   |
| `dart`                             | `// ignore: <rule> -- <reason>` on the line above                   |
| `phpstan`                          | `// @phpstan-ignore <rule> (<reason>)` on the line above            |
| `shellcheck`                       | `# shellcheck disable=SC<n> # <reason>`                             |

[`dx check --accept-existing`](check.md#accept-the-findings-you-have-now) writes these for all current findings. Some shipped configs turn comments off; see [Quality tools](quality-tools.md).

For `trivy_config` and `trivy_image_config`, add an [exception](config.md#securitytoml-exception) to `security.toml`, where `advisory` is the rule and `package` the file (`"*"` for all):

```toml
[[exception]]
scanner = "trivy_config"
advisory = "DS-0002"
package = "app/Dockerfile"
versions = "*"
reason = "The base image needs root."
expires = "2027-06-01"
```

## Choose tools

In `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.settings(skip_tools = ["typos"])
dx.tools(language = "python", lint = ["-pydoclint"])
dx.tools(language = "go", format = [], lint = [], typecheck = [])
```

A plain list replaces a language's default tools, and entries starting with `+` or `-` adjust them. An empty list turns that check off. `skip_tools` drops a tool everywhere. See the [`dx.tools` reference](config.md#dxtools), and [`# dx:exclude`](config.md#leave-out-a-folder) to leave out a folder.

[Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists the defaults. If a language without its own file names, such as `kubernetes`, is only loaded through your own macros, add `dx.tools(language = "kubernetes")`.

## Lint for other hosts

```sh
dx lint --hosts=windows_x86_64,linux_arm64 //cli/...
dx lint --hosts=web_wasm32 //web/...
```

This finds problems in platform-specific Rust, Go, C and C++ code, such as browser-only code. One build runs per host, and an unknown name exits `2`.

## Breaking Protocol Buffers changes

`dx lint` runs `buf breaking` when you give it an image of the old API. Build the image with `buf build`, check it in, and name it with a Bazel flag:

```sh
dx lint //proto/... -- --@rules_dx//config:buf_breaking_against=//proto:base.binpb
```

## Extra lint checks

`dx lint` also reports `dx/generated-drift` (a committed generated file is out of date or unstaged) and `dx/tracked-local-state` (dx local state is committed). Without `--apply` it also fails on [build output](check.md#build-output-check) in your change.

## Fix BUILD deps

`dx lint --apply` removes unused `deps` for Rust and C# (including NuGet packages), and `dx typecheck --apply` removes and adds them for Java, Kotlin and Scala. A JVM dependency that is also in `runtime_deps` is never reported. Tag a target `dx-keep` to leave it alone, for example if it loads a package by a computed name.

## Bazel options

Options after `--` go to Bazel, such as `dx lint //cli/... -- --config=ci`. Ones dx sets itself, such as `--aspects`, exit `2`.

The [Bazel preset](https://devhusdk.github.io/rules_dx/docs/bazel-preset.html) sets defaults in `.dx/bazelrc`; override them in `.bazelrc` after the import. It pins `TZ`, `SOURCE_DATE_EPOCH` and `PYTHONHASHSEED` with both `--action_env` and `--host_action_env`, so change both, or unset one with `--action_env==NAME`. `SOURCE_DATE_EPOCH` is the start of 1980 UTC; with a `TZ` west of UTC, set it to `315619200` or Python's zip step fails.
