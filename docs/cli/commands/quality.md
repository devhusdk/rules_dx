# Lint, typecheck and format

Use these commands to find and fix code problems before review.

```sh
dx lint
dx typecheck
dx format
```

`dx lint` runs linters. `dx typecheck` runs type checkers, or compilers in check mode. `dx format` checks formatting. Each prints what it finds and changes nothing. To write the fixes, add `--apply`:

```sh
dx format --apply
dx lint --apply //apps/web/...
```

Which tools run depends on the languages in your repo. You can [choose other tools](#choose-tools) in `MODULE.bazel`. [Quality tools](quality-tools.md) lists the tools and shows how to change a rule.

More examples:

```sh
dx format --here
dx lint cli/src/main.rs
dx lint --diff //cli/...
dx lint --apply --unsafe //cli/...
dx lint --breaking-against=origin/main //proto/...
dx lint --hosts=windows_x86_64,macos_arm64 //cli/...
dx lint --report sarif=lint.sarif
dx typecheck --fail-on error //cli/...
```

## Usage

```text
dx lint [--offline] [--apply] [--diff] [--unsafe] [--online] [--hosts <host,...>] [--breaking-against[=REF]] [--here] [scope ...] [-- bazel-options ...]
dx typecheck [--offline] [--apply] [--diff] [--here] [scope ...] [-- bazel-options ...]
dx format [--offline] [--apply] [--diff] [--here] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                                                                       |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--offline`                                                                            | Downloads nothing. Uses only what an earlier run of the command downloaded. [`dx fetch`](fetch.md) does not download the quality tools.                            |
| `--apply`                                                                              | Writes the fixes.                                                                                                                                                  |
| `--diff`                                                                               | Prints the fixes as a patch on stdout instead of the findings, and writes nothing. With `--apply`, prints the patch of what was written. Not with `--output json`. |
| `--unsafe`                                                                             | `lint` only. Also includes fixes that a tool marks unsafe, such as the unsafe fixes of `ruff`. Needs `--apply` or `--diff`.                                        |
| `--fail-on info\|warning\|error`                                                       | Fails on findings at this severity or above. Default `warning`.                                                                                                    |
| `--report sarif=<dest>`                                                                | `lint` and `typecheck` only. Writes SARIF, the static analysis results format code hosts read. Repeatable. `-` is stdout.                                          |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                                                                  |
| `--online`                                                                             | `lint` only. Also checks external links. Needs network. Not with `--offline`.                                                                                      |
| `--breaking-against[=REF]`                                                             | `lint` only. Also reports [breaking Protocol Buffers changes](#breaking-protocol-buffers-changes). `REF` defaults to `origin/HEAD`.                                |
| `--hosts <host,...>`                                                                   | `lint` only. Lints [for other hosts](#lint-for-other-hosts) and platforms. Repeatable. Not with `--apply` or `--diff`.                                                           |
| `--max-findings <n>`                                                                   | Prints at most `n` findings per tool in JSON output. Default `50`; `0` prints all. Needs `--output json`.                                                          |
| `--include-edits`                                                                      | Adds the full edits to the JSON `change` events. Needs `--output json`.                                                                                            |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                                                                             |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                                                                            |

## Scopes

A scope is a Bazel target, a pattern, a file or a directory. A target is something Bazel can build, named by a label such as `//cli:dx`. A pattern such as `//cli/...` means every target under `cli`. With no scope, the commands run on `//...`, the whole workspace.

- A file checks the targets in its own package that use it, and the targets there that compile it through one of them, such as a `rust_test` with `crate` or a `go_test` with `embed`. dx reports the findings of all these targets in all of their files, and `--apply` fixes them too.
- When none of these targets checks the file, dx warns with `files_unchecked` and names `dx check //...`.
- With `//...`, `//pkg/...` or a directory, dx prints a `files_unchecked` line for each file in that tree that is in the table of [Files that are only checked](generate.md#files-that-are-only-checked) and that no target checks, and for each source file of another language that no target lists. It also prints one line for each target that uses source files that no target checks, such as in `embedsrcs`. The exit code does not change. [`dx check`](check.md#scopes) fails on these files.
- A file that no target uses exits `2`.
- Targets that do not fit the target platform are skipped. When no target that lists a file you name fits it, dx warns with `files_unchecked` and names the file, the targets and the reason. The exit code does not change.
- A target tagged `dx-has-checks` has its own check targets, named after it, such as `mylib.lint` for `mylib`. dx runs them when you check the target and reports the results under its name. To turn one command off for a target, tag it `no-format`, `no-lint` or `no-typecheck`. A tagged target that has no check target for a command, and no such tag, fails that command with `invalid_config`.
- A pattern leaves out the check targets of a target tagged `manual`. Name the target to check it. dx prints a `targets_skipped` note for each target it leaves out this way, by a `no-` tag, because the target does not fit the platform, because its package has errors, or because a Bazel filter such as `--build_tag_filters` leaves out its check target.
- dx checks only targets of the dx rules. It prints a `targets_skipped` note for any other target that lists a source file that dx can check and no selected target checks, such as a `py_library` of `@rules_python` or a rule of your own, and for a dx rule that has no check targets. For a target you name, also through a file, an `alias` or a `test_suite`, this includes a target tagged `manual`, a `filegroup`, and a file in any attribute except `data`. For a file you name, the note is about that file only. dx also prints the note for a label you name when no check belongs to it, such as a `genrule`. The exit code does not change. To check the file, list it in a target of the dx rule of its language. A `no-format`, `no-lint` or `no-typecheck` tag turns the note off for that command.
- Changing a file that `.bazelrc` names can affect every target. When you pass such a file, dx checks its owners and tells you to run `dx check` for the rest.

See [Scope defaults](scope-defaults.md).

## Output

Text prints one line per finding:

```text
path:line:column: severity: message [tool/rule]
```

For example, `[ruff/F401]` is rule `F401` of `ruff`. The same finding from several targets prints once with a count, such as `(x3)`.

When the run completes, dx prints a summary on stderr. `--quiet` hides it. When files need changes, dx prints how many and the `--apply` command that fixes them. With `--apply`, it prints each file it wrote.

`--diff` prints the patch on stdout. `Not applied:` and `Conflict:` lines go to stderr.

JSON emits `command_started`, the events below and `command_finished`:

- Each finding is a `diagnostic` event with `tool`, `rule`, `severity` and `message`. `count` and `origins` say how many targets reported it and which.
- Each file with fixes is a `change` event. Its `effect` is `proposed`, `applied` or `refused`. A refused change has a `reason`:
  - `stale_source`: the file changed while dx ran.
  - `unreadable_source`: dx could not read the file.
  - `invalid_edits`: the edits do not fit the file.
  - `write_failed`: dx could not write the file. The line also gives the system's error, as in `Not applied: a.py (write_failed: No space left on device)`. JSON output puts it in the `error` field of the `change` event.
  - `outside_workspace`: the file is a link to a file outside the workspace.
  - `incomplete_collection`: the run did not complete.
  - `breaks_build`: a target no longer builds with the lint fixes, so dx put the file back.
  - `conflicting_digests`: targets saw different versions of the file.
  - `conflicting_candidates`: targets have fixes that disagree, or a formatter changes the file for one target and finds it clean for another.
- A check with fixes to apply emits a `changes_proposed` notice with the `--apply` command.
- A tool that was skipped emits a `tool_skipped` notice with the reason.
- When `--max-findings` leaves findings out, a `findings_truncated` notice says how many. `command_finished` still counts all of them.
- An untracked file that dx must read but can't is skipped with an `unreadable_file` notice.

### Severities

A finding is `info`, `warning` or `error`. By default warnings and errors fail the run. `--fail-on info` fails on every finding, and `--fail-on error` on errors alone.

## Reports

`dx lint` and `dx typecheck` write `sarif`. `dx format` has no report. A relative path starts at the workspace root. `--report sarif=-` writes to stdout and moves the findings to stderr. See [Reports](README.md#reports).

## Exit codes

| Code         | Meaning                                                                                                                   |
| ------------ | ------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                  |
| `1`          | A finding at or above `--fail-on`, a file that needs changes, a fix that was not applied, or a run that did not complete. |
| `2`          | A usage or scope error.                                                                                                   |
| `36`         | `git` or `buf` could not run, or dx could not read a path in the scope or write its temporary files.                      |
| Bazel's code | Bazel failed.                                                                                                             |

See [Exit codes](README.md#exit-codes) for the codes every command shares.

## When a fix is not written

- The run did not complete (`incomplete_results`), for example because a target does not build. dx writes no fixes. Fix the build and run again.
- Two fixes disagree about a file. dx leaves the file as it is and prints a `Conflict:` line.
- A formatter gives two answers for a file in two targets, for example because each target has its own language version. dx leaves the file as it is and prints a `Conflict:` line. Set one version in the formatter's configuration, such as `runner.dialect` in `.scalafmt.conf`.
- The lint fixes break the build (`verification_failed`). After `dx lint --apply` writes fixes, it builds the lint checks again. When that fails, dx puts back the files that the compile errors name and builds again. It keeps the other fixes when they build. Otherwise it puts back every file that the lint run changed; run `dx lint --apply <file>` for one file at a time to keep the fixes that build. dx builds only the targets of the paths you give it, so a target you left out can still break. A file that changed again in the meantime stays as it is, and dx names it.
- The file changed while dx ran. Run the command again.
- The fixes of a target never settle (`not_converged`), for example because two tools undo each other's changes. That target gets no fixes; other targets still do.
- The file is a link to a file outside the workspace.

## Silence one finding

Use the tool's own comment on the line and [give a reason](../../ast-grep.md#give-a-reason). For example:

| Tool                               | Form                                                                         |
| ---------------------------------- | ---------------------------------------------------------------------------- |
| `pydoclint`, `ruff`                | `# noqa: <code> <reason>`                                                    |
| `ty`                               | `# ty: ignore[<rule>] <reason>`                                              |
| `clippy`                           | `#[expect(clippy::<lint>, reason = "...")]`. `#[allow]` is a finding itself. |
| `biome`                            | `// biome-ignore <rule>: <reason>`                                           |
| `errcheck`, `govet`, `staticcheck` | `//lint:ignore <rule> <reason>` on the line above                            |
| `dart`                             | `// ignore: <rule> -- <reason>` on the line above                            |
| `phpstan`                          | `// @phpstan-ignore <rule> (<reason>)` on the line above                     |
| `shellcheck`                       | `# shellcheck disable=SC<n> # <reason>`                                      |

To write these comments for all the findings you have now, run [`dx check --accept-existing`](check.md#accept-the-findings-you-have-now). It works for the tools that dx can write a comment for, and says which findings are left.

Some shipped configs turn these comments off. See the notes in [Quality tools](quality-tools.md).

To accept a `trivy_config` or `trivy_image_config` finding, add an exception to `security.toml`:

```toml
[[exception]]
scanner = "trivy_config"
advisory = "DS-0002"
package = "app/Dockerfile"
versions = "*"
reason = "The base image needs root."
expires = "2027-06-01"
```

`scanner` is the tool, `advisory` is the rule and `package` is the file. `package = "*"` covers every file. The finding comes back after `expires`. See the [`[[exception]]` table](config.md#securitytoml-exception).

## Choose tools

Pick the tools in `MODULE.bazel` at the workspace root:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.settings(skip_tools = ["typos"])
dx.tools(language = "python", lint = ["-pydoclint"])
dx.tools(
    language = "toml",
    format = ["taplo"],
    lint = ["taplo"],
)
dx.tools(
    language = "go",
    format = [],
    lint = [],
    typecheck = [],
)
```

- A plain list replaces the default tools of that language.
- A list where each entry starts with `+` or `-` adds to the defaults or removes from them.
- An empty list, such as `format = []`, turns that check off for the language. Set all three lists to `[]` to turn the language off.
- `skip_tools` drops a tool from every language.

Changes apply on the next run, of `dx` and of plain `bazel`. See the [`dx.tools` reference](config.md#dxtools) for every attribute. To leave a folder out, use [`# dx:exclude`](config.md#leave-out-a-folder).

### Default tools

[Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists the default tools of each language. Every tool runs by default, except the few that the page lists with the reason.

dx finds a language by its files. It finds a language without a file name of its own, such as `kubernetes`, by the rules that your `BUILD` files load from rules_dx. When only a macro in a `.bzl` file of yours loads them, the targets skip tools and dx prints a note for each. To run the tools, add `dx.tools(language = "kubernetes")` to `MODULE.bazel`.

## Lint for other hosts

`--hosts` lints your code as it builds for other hosts, from the machine you are on:

```sh
dx lint --hosts=windows_x86_64,linux_arm64 //cli/...
```

You can also name a platform that is not a host, such as `web_wasm32`, `wasip1_wasm32` or `android_arm64`. Use it for code that only that build compiles, such as the code of a browser build:

```sh
dx lint --hosts=web_wasm32 //web/...
```

It finds problems in platform-specific Rust, Go, C and C++ code. dx runs one build per host and reports the findings of all hosts together. When one host's build fails, the run fails with Bazel's exit code. An unknown name exits `2`.

## Breaking Protocol Buffers changes

`--breaking-against` runs `buf breaking` against the commit where your branch left `REF`:

```sh
dx lint --breaking-against=origin/main //proto/...
```

Each target compares its own proto files, so a deleted proto file is not reported. The command fails when `REF` names no commit or shares no history with `HEAD`. In CI, fetch the full history first.

buf is `DX_BUF_BIN` when set, an absolute path, else `@rules_dx//core/quality/artifacts:buf`.

## Lint external links

`dx lint` checks links to local files. To lint external links too, add `--online`:

```sh
dx lint --online //docs/...
```

In AsciiDoc and reStructuredText files only full URLs, such as `https://` and `file://` links, are checked. A relative link to a missing file is not reported.

## Extra lint checks

`dx lint` also reports a few problems in the repo itself, with `dx` as the tool:

- `dx/generated-drift`: a committed file that dx generates differs from what dx would write, or has changes that you have not staged with `git add`.
- `dx/tracked-local-state`: the local state of dx is committed to git. The message names the command that removes it.

Without `--apply`, `dx lint` also fails when your change adds build output or a very large file. See [Build output check](check.md#build-output-check).

## Fix BUILD deps

`--apply` can also fix the `deps` in your `BUILD` files. `dx lint --apply` removes unused `deps` for Rust and C#. `dx typecheck --apply` does the same for Java, Kotlin and Scala, and also adds missing ones. Targets tagged `dx-keep` stay as they are.

For C#, an unused NuGet package is removed too. dx keeps a package when your program may load it while it runs: its name appears in a string, an attribute or a settings file, it plugs into another package, or it brings native files, data or analyzers. If your program builds the package name in another way, tag the target `dx-keep`.

## Bazel options

Options after `--` go to Bazel:

```sh
dx lint //cli/... -- --config=ci
```

Options that dx sets itself, such as `--aspects`, `--output_groups` and `--nokeep_going`, exit `2`. To download all build outputs, pass `--remote_download_outputs=all`. In a workspace with Rust, dx also needs its own values for the clippy and rustc output diagnostics settings, so another value exits `2`.

[Bazel preset](https://devhusdk.github.io/rules_dx/docs/bazel-preset.html) lists the flags dx sets in `.dx/bazelrc`. To change one, set it again in `.bazelrc` after the line that imports `.dx/bazelrc`.

`TZ`, `SOURCE_DATE_EPOCH` and `PYTHONHASHSEED` each have an `--action_env` line and a `--host_action_env` line, for the tools of the build itself. Change both together. To unset a variable, write `=` before its name:

```text
common --action_env==SOURCE_DATE_EPOCH
common --host_action_env==SOURCE_DATE_EPOCH
```

`SOURCE_DATE_EPOCH` is the start of 1980 in UTC, the first time a zip file can hold. In a time zone west of UTC that moment is still in 1979, and Python fails with `ZIP does not support timestamps before 1980`. If you set `TZ` to such a zone, also set `SOURCE_DATE_EPOCH` to `315619200`, one day later.

The formatters and linters that dx starts itself get the default values of the three variables, whatever these lines say. `tinymist` gets no `SOURCE_DATE_EPOCH`, because it takes that time as the current date of the document.

A check that is a build action of its own, such as a compiler check, `clang-tidy` or a Go analyzer, does not get these values from dx. It keeps the environment of its Bazel action.
