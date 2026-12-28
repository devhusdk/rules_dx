# `dx check`

Use `dx check` to find and fix generated-file drift, formatting, lint and type errors in one run before you push. With no scope, or with `//...`, it also runs every test. `--apply` runs no tests.

```sh
dx check //pkg/...
dx check --coverage --report lcov=lcov.info
dx check --apply //pkg/...
dx check --diff //pkg/...
dx check --accept-existing //pkg/...
dx check --output json --report sarif=out.sarif //pkg/...
dx check --report results=results.json
```

`dx check` runs `dx generate`, `dx format`, `dx lint` and `dx typecheck` in that order. By default it only reports. `--apply` writes the fixes, then checks again without writing. When a fix changes a file that a dx lock is made from, such as `pubspec.yaml`, dx writes that lock again before the next check.

When a run without `--apply` fails and `--apply` can change files, the output ends with a `next:` line that names the command. Fix by hand what is left after it.

## Run it in CI without installing dx

`bazel build //...` and `bazel test //...` do not run the formatters, linters and type checkers of dx. Add this command to your CI job, in a repo where you ran [`dx init --apply`](init.md) and committed what it wrote:

```sh
bazel run @rules_dx//dx/launch:dx -- check //...
```

Bazel gets and runs dx, so the job needs no install step for it. The command fails on warnings and errors. With `--fail-on info`, it fails on every finding. With `//...`, it also runs every test, so you do not need a separate `bazel test //...` step.

Everything after the first `--` goes to dx. Put flags for Bazel after a second `--`:

```sh
bazel run @rules_dx//dx/launch:dx -- check //... -- --jobs=4
```

## Accept the findings you have now

When you add dx to a repo with many findings, accept them in one step. After that, only new findings fail the check:

```sh
dx check --apply
dx check --accept-existing
dx check
```

Run `dx check --apply` first. It fixes what the tools can fix, so you accept less.

`--accept-existing` writes an ignore comment for each finding that the check reports now, then checks again. It writes to your files without `--apply`. To see the changes first, add `--diff`:

```sh
dx check --accept-existing --diff //pkg/...
```

Each comment names the rule and a reason:

```python
import os  # noqa: F401 accepted as existing by dx
```

To write your own reason, add `--reason`:

```sh
dx check --accept-existing --reason "from before we used dx"
```

dx ends with one line per tool, such as `ruff: accepted 3, left 1 (1: the file is not formatted, run dx format --apply first)`. It says why a finding is left:

- dx never accepts a syntax or compile error. Fix it.
- dx cannot write ignores for every tool yet. Fix the finding, [write the ignore yourself](quality.md#silence-one-finding), change the rule in the tool's config, or [turn the tool off](quality.md#choose-tools).
- dx leaves files that Git does not track, files that need formatting, notebooks, generated files, and files marked `linguist-generated` or `linguist-vendored`.
- dx does not write through a symbolic link. It writes the ignore in the file the link points to, when the check covers that file too.

dx takes an ignore back when it does not hide the finding or when it causes a new one. When a finding elsewhere changes during the run, dx takes every ignore back and names that finding. When a run does not finish or you cancel it, dx puts your files back.

When no target checks a file, dx still accepts the findings in the other files. It names the file in a `files_unchecked` line and exits `1`, as `dx check` does.

The tests and the commit check do not run with `--accept-existing`.

## Usage

```text
dx check [--offline] [--here] [--coverage] [--no-coverage-min] [--apply] [--diff] [--unsafe] [--accept-existing] [--reason <text>] [--include-edits] [--max-findings <n>] [--fail-on info|warning|error] [--report sarif|lcov|sources|results=<dest>] [scope...] [-- bazel-options...]
```

Args after `--` go to Bazel.

## Flags

| Flag                             | What it does                                                                                                                                                                                                           |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--offline`                      | Download nothing. Use only what an earlier run of the command downloaded. [`dx fetch`](fetch.md) does not download the quality tools. Not with `--apply`, which can download packages to refresh lock files.           |
| `--apply`                        | Write fixes, then verify with a read-only check.                                                                                                                                                                       |
| `--diff`                         | Print the edits as a patch.                                                                                                                                                                                            |
| `--unsafe`                       | With `--apply` or `--diff`, also include fixes the tools mark unsafe. Without either, exits `2`. The read-only check after `--apply` runs without it.                                                                  |
| `--accept-existing`              | Write an ignore for each finding the check reports now, then check again. With `--diff`, only print the changes. With `--apply`, `--coverage`, `--offline`, `--report` or `--unsafe`, exits `2`.                       |
| `--reason <text>`                | The reason in each ignore. Default `accepted as existing by dx`. A reason that a tool could read as part of its ignore exits `2`. Without `--accept-existing`, exits `2`.                                              |
| `--here`                         | Use the current directory tree: `//path/...`, or `//...` at the workspace root.                                                                                                                                        |
| `--coverage`                     | With the whole `//...` scope, run the tests under coverage, in a `coverage` phase instead of the `test` phase. With a narrower scope, `--here` or `--apply`, exits `2`.                                                |
| `--no-coverage-min`              | With `--coverage`, report a miss of `coverage_min` without failing on it. The `coverage` event and the `sources` report still say `fail`. `coverage_min_changed_lines` still applies. Without `--coverage`, exits `2`. |
| `--fail-on info\|warning\|error` | Fail on findings of this severity or worse. Applies to `format`, `lint` and `typecheck`.                                                                                                                               |
| `--include-edits`                | Add full edits to JSON change records. Needs `--output json`.                                                                                                                                                          |
| `--max-findings <n>`             | Print at most `n` findings per tool in JSON output. Default `50`. `0` means no limit. Needs `--output json`.                                                                                                           |
| `--report sarif=<dest>`          | Merge the `lint` and `typecheck` findings into one SARIF file. Repeatable. `-` (stdout) is rejected.                                                                                                                   |
| `--report lcov=<dest>`           | With `--coverage`, write the lcov report of the coverage phase. Without `--coverage`, exits `2`.                                                                                                                       |
| `--report sources=<dest>`        | With `--coverage`, write the coverage sources report of the coverage phase. Without `--coverage`, exits `2`.                                                                                                           |
| `--report results=<dest>`        | Write the test results of the `test` or `coverage` phase, with each test's time, shard, size and timeout. Not written when no tests run. `-` (stdout) is rejected.                                                     |
| `-o, --output text\|json`        | Choose the output format.                                                                                                                                                                                              |
| `--workspace <dir>`              | Use this workspace directory.                                                                                                                                                                                          |
| `-q, --quiet`                    | Hide summaries, phase lines and the BES results line.                                                                                                                                                                  |
| `-v, --verbose`                  | Show more logs.                                                                                                                                                                                                        |
| `--color auto\|always\|never`    | Set color output.                                                                                                                                                                                                      |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                                                                                                                             |

`dx check` has no `--platform`, `--debug` or `--release`. The checks build for your machine in the `dx_build_dev` [build mode](build.md#build-modes), so `dx test` can reuse their work. To lint for other machines, use [`dx lint --hosts`](quality.md#lint-for-other-hosts).

To write fixes offline, run `dx format --apply --offline` or `dx lint --apply --offline`.

## Scopes

A scope picks what to check. Pass a label such as `//pkg:target` (one Bazel target), a pattern such as `//pkg/...` (every target in `pkg` and below), or a workspace file or directory. With no scope, dx checks `//...`, every target in the workspace.

- `--here` uses the current directory tree.
- `--here` does not combine with scopes.
- The format, lint and typecheck phases leave out `filegroup`, `genquery`, `genrule`, `starlark_doc_extract` and `test_suite` targets, which report no findings.
- With a scope narrower than `//...`, dx fetches the tools only for the languages that targets in scope take as sources. Files listed only in `data`, a `filegroup` or a `genrule` do not count.
- The generate phase writes only the `BUILD` files of packages in scope. A file or `//pkg:target` is its own package. `//pkg/...` or a directory is the tree under it.
- A path that dx cannot check fails the run with exit `2` before the format, lint and typecheck phases, also when other paths in the scope can be checked. A file that no target uses reports `no_owner`. A directory with no `BUILD` file in it or below it reports `invalid_scope`. The message names the path. With `--apply`, the generate phase first writes the `BUILD` files, so a new source file that it adds to a target is checked in the same run.
- A file selects the targets in its own package that use it, and the tests and other targets there that compile it through one of them, such as a `rust_test` with `crate` or a `go_test` with `embed`. dx reports every finding of all these targets, also in their other files, and `--apply` writes those fixes.
- When none of the selected targets checks the file, such as a file listed only in a `filegroup`, dx warns with `files_unchecked`. Run `dx check //...` to include the targets of other packages.
- When no target that lists the file fits the platform, dx warns with `files_unchecked` and names the file, the targets and the reason. The exit code stays `0`. Check the file on a platform that the target supports.
- `dx check` exits `1` for a dx target in scope whose sources dx [cannot read](generate.md#output), such as `srcs = my_function()`.
- With `//...`, `dx check` exits `1` for an [unused `resolve` line](generate.md#unused-directives).
- With `//...`, `dx check` exits `1` with `mixed_dependency_sets` when one binary or test uses packages from two [dependency sets of the same language](dependency-sets.md#keep-one-set-per-program). The message names both sets and the targets that use them. Not with `--apply`.
- With `//...`, `//pkg/...` or a directory, `dx check` exits `1` when no target checks a file in that tree that is in the table of [Files that are only checked](generate.md#files-that-are-only-checked). It prints a `files_unchecked` line for each file, or one for each target that uses such files. Run `dx generate --apply` to add the file to a target.
  - It also reports a source file of any other language that dx checks, such as `a.py`, `lib.rs` or `Dockerfile`, when no target lists it. If `dx generate --apply` adds the file to no target, list it in a rule of its language. For such a file, any rule that names it in any attribute counts, except as the next point says, also in `data` and also when the target is tagged `manual`. A `genrule`, an `alias`, a `dx_tool_config`, a `dart_config` or a plain `filegroup` does not count. dx checks the file only when a target lists it as a source.
  - When a dx target uses a file but does not check it, and no other target does, dx prints one `files_unchecked` line for the target instead of one for each file. `dx check` fails when a file of the table is among them, and the line names these first. It does not fail for other source files. Examples are `embedsrcs` of a `go_library` and `compile_data` of a `rust_library`. The line names up to three files and the number of the others. Run `dx generate --apply`. If that adds the file to no target, list it in a rule of its language. To leave it out, list it in a `filegroup` tagged `no-format`, `no-lint` and `no-typecheck`. dx prints no line for a file in `data`.
  - A file of the table listed only in `data`, a `genrule`, a `dx_tool_config`, a `dart_config`, a plain `filegroup` or a target tagged `manual` counts as unchecked. A `filegroup` tagged `no-format`, `no-lint` and `no-typecheck` turns the checks off for its files, and dx does not report them.
  - dx does not report lock files, symbolic links, files that Git ignores, files with `.local.` in their name, the files dx writes in `third_party/rules_dx`, files in a directory that starts with a dot and is not `.github` or a package, Qt translations, directories under `ignore_directories` in `REPO.bazel`, or packages that you leave out with `# dx:exclude`.
  - dx does report files under `# gazelle:exclude` and `# gazelle:ignore`.
  - A target in any package counts, also one outside the scope, so a directory gets the same answer as `//...`. When no target in or near the scope checks a file, dx loads all packages to look for one.
  - When the `BUILD` file of the root package loads nothing from `@rules_dx`, dx prints the lines but does not fail.
  - When dx finds no target for a file and Bazel cannot load every package, dx says that it cannot tell and does not fail.
- A `js_library` is type-checked when it has one `tsconfig.json`, in `srcs` or as a `ts_config` in `deps`; with none or several dx says that it skipped the files. A `vue_library`, `svelte_library`, `astro_library` or `mdx_library` with none is type-checked with the default options of dx, and with several dx also skips it and says so. `dx generate` adds the nearest `tsconfig.json` to the `deps` of these four, unless the target lists its own config. A file without an extension in the `srcs` of a `sh_binary`, `sh_library` or `sh_test` is checked as shell when its first line names a shell, such as `#!/usr/bin/env bash`. Otherwise dx reports `not-a-shell-script` for it as an info finding. `ast_grep` and the Python tools read only Python notebooks, and dx reports `not-a-python-notebook` as an info finding for a notebook in another language. dx does not check or name files that a target lists only in `data`.
- dx formats, lints and spell checks a file in `textual_hdrs` or `additional_compiler_inputs` of a C or C++ target. It does not run `clang_tidy` or `clang_syntax` on the file by itself, because such a file may not compile alone. These tools check it as part of the sources that include it. dx prints a note that names the file.
- dx also checks a source in `linkstamp` of a `cc_library`, `hdrs` of a `fortran_library`, `fortran_binary`, `fortran_test` or `swift_library`, `extra_srcs` of a Haskell or Zig target, `test_runner` of a `zig_test`, `types` of a `js_library` or a framework library such as `vue_library` and `declaration_srcs` of a TypeScript target. When such a file does not compile by itself, dx does not run the tools that need the compile command on it and prints a note that names the file.
- In a Go target with `cgo = True`, dx formats and spell checks the C and C++ sources, but does not run `clang_tidy` or `clang_syntax` on them, because the target has no C or C++ compile command. dx prints a note that names these files. To check them fully, put them in a `cc_library` from `@rules_dx//cc:defs.bzl` and list it in `cdeps`.
- A target tagged `manual` that uses the file only through an aspect, such as a lint tool, is left out unless no other target uses the file.
- A target tagged `dx-has-checks` has its own check targets, named after it, such as `mylib.lint` for `mylib`. dx runs them when you check the target and reports the results under its name. To turn one command off for a target, tag it `no-format`, `no-lint` or `no-typecheck`. A tagged target that has no check target for a command, and no such tag, fails that command with `invalid_config`.
- A pattern leaves out the check targets of a target tagged `manual`. Name the target to check it. dx prints a `targets_skipped` note for each target it leaves out this way, by a `no-` tag, because the target does not fit the platform, because its package has errors, or because a Bazel filter such as `--build_tag_filters` leaves out its check target.
- dx checks only targets of the dx rules. It prints a `targets_skipped` note for any other target that lists a source file that dx can check and no selected target checks, such as a `py_library` of `@rules_python` or a rule of your own, and for a dx rule that has no check targets. For a target you name, also through a file, an `alias` or a `test_suite`, this includes a target tagged `manual`, a `filegroup`, and a file in any attribute except `data`. For a file you name, the note is about that file only. dx also prints the note for a label you name when no check belongs to it, such as a `genrule`. The exit code does not change. To check the file, list it in a target of the dx rule of its language. A `no-format`, `no-lint` or `no-typecheck` tag turns the note off for that command.
- A `# gazelle:exclude` directive does not exclude a directory from checks: its `BUILD`, `.bzl` and `MODULE.bazel` files are still formatted and linted. A package under that directory needs `exports_files` for these files, and Bazel names a missing one. To leave a directory out, add it to `ignore_directories` in `REPO.bazel`.

Read [Scope defaults](scope-defaults.md) for details.

## Phases

- Every phase runs, even after an earlier phase reports findings. The run still exits nonzero.
- A stale or missing dependency lock fails the check with `lock of <set> is stale; run dx generate --apply`. This covers `<ecosystem>.lock.json`, `pubspec.lock` and a `maven_install.json` that dx writes, not one that rules_jvm_external pins.
- A stale `MODULE.bazel.lock` fails the check for every scope. When the scope reaches the workspace root, an untidy root `MODULE.bazel` also fails it. `dx check --apply` fixes both.
- Without `--apply`, `format`, `lint` and `typecheck` share one Bazel build. Each phase still reports only its own targets, findings and exit code.
- A check of `//...` in CI, or on a Bazel server with a heap below 8.5 GB, drops Bazel's analysis cache in the phases after `generate` to save memory. With a larger heap, a rerun on the same server reuses the cache.
- When dx drops the analysis cache, the tests run in the build that `format`, `lint` and `typecheck` share, so Bazel analyzes the workspace once. With `--coverage`, that build is one `bazel coverage` command. All phases of that build then report after the last test ends. With `--test_filter` after `--`, the tests keep their own command.
- The run stops when the scope is bad, `generate` fails, Bazel cannot run, or you cancel.
- When something stops Bazel during the build that `format`, `lint` and `typecheck` share, such as the [`DX_STOP_AT`](README.md) time, each of them still reports what the build finished and fails. The `test` or `coverage` phase does the same when its tests ran in that build, and names the tests that did not finish. Otherwise it is skipped.
- With `--apply`, the run also stops when a phase fails to compile. The remaining phases are skipped.
- With `--apply`, dx removes each dependency that no source of your target imports. See [Targets you name yourself](generate.md#targets-you-name-yourself).
- With `--apply`, dx runs `format` again after `typecheck` when `lint` or `typecheck` wrote a file. It then runs `generate` again when any of these phases wrote a file.
- A check of `//...`, named or by default, ends with a `test` phase that runs every test. A check of a narrower scope has no `test` phase. `--apply` skips it.
- With `--coverage`, a `coverage` phase takes the place of the `test` phase and runs every test once. A test that cannot run under coverage still runs: one tagged `no-coverage` runs without it, and one tagged `dx-no-coverage-collector` runs and reports no lines. A `--test_tag_filters` line in a `.bazelrc` file does not apply to this phase. To leave tests out, pass the flag after `--`.
- The `coverage` phase applies the minimums in `MODULE.bazel`, the same gate `dx coverage` applies. With `--no-coverage-min`, a miss of `coverage_min` does not fail the phase, and the problems that minimum turns into errors stay warnings. The changed-line minimum compares against the merge base of `HEAD` with the default branch. See [Coverage minimums](coverage.md#coverage-minimums).
- A `test` or `coverage` phase with no tests is skipped.
- The `test` and `coverage` phases print a failed test as soon as it finishes, with the last 40 lines of its `test.log`, as in [`dx test`](test.md#output). They print `dx: <phase>: <finished>/<total> tests finished, <failed> failed, <elapsed>` on stderr every 60 seconds. When the tests run in the shared build, Bazel's own progress lines show instead, and dx prints the failed tests in the phase of the tests.
- When you cancel a `test` or `coverage` phase, dx prints the count line and `dx: <phase>: not finished: <labels>` on stderr.
- A failed run ends with a `dx: phases:` line on stderr.

### Commit messages

Set this in `MODULE.bazel` to lint commit subjects:

```starlark
dx.settings(commits = "conventional")
```

Then `dx check` checks every commit subject since the merge base of `HEAD` with the default branch: `origin/HEAD`, else the first of `origin/main`, `main`, `origin/master` and `master` that exists. Each subject that is not a conventional commit is a `warning` with its sha, and the run exits `1`. Merge commits are skipped. When the clone is shallow and dx finds no merge base, the run fails with `commits_unavailable` and exits `1`. Any other checkout with no Git history or no merge base skips the check. When `git` itself fails, for example on a repository it cannot read, the run fails with `commits_unavailable` and exits `1`. It does not run under `--apply`. Without the setting, it is off.

### Released patch fixes

In a workspace with `patches/upstream.py`, as in rules_dx itself, `dx check` reads the `Upstream:` line of each patch of a `single_version_override` whose version changed since the merge base of `HEAD` with the default branch. It runs `//patches:upstream` for them. A patch whose upstream fixes are all in a release at or below the new version is a `warning`, and the run exits `1`. When `//patches:upstream` cannot run, dx prints a warning and goes on. It does not run under `--apply`.

### Build output check

Before any phase, `dx check` fails when your change adds build output or a large file:

- a new file under `target/`, `node_modules/`, `__pycache__/`, `.gradle/`, `.venv/`, or a top-level `bazel-*` directory;
- a new `bazel-*` symlink in any directory;
- a new file under a `build/` directory that has no `BUILD`, `BUILD.bazel`, `pom.xml`, `CMakeLists.txt`, `build.gradle`, `Cargo.toml`, `package.json`, `go.mod` or `pyproject.toml` in it. A `build/` directory is kept when the `Cargo.toml` beside it sets `build = "build/..."`;
- a changed file over 1 MiB. Lock files such as `MODULE.bazel.lock` are exempt.

To keep such a path, list it in `MODULE.bazel`. An entry ending in `/` keeps everything under that directory:

```starlark
dx.settings(allowed_large_files = ["assets/video.mp4", "testdata/big/"])
```

A path the check finds fails the run with `build_output_in_change` and exit `1`, before Bazel starts. When `git` fails, dx exits `36` with `build_output_git_failed`. Outside a Git checkout, this check is skipped. When dx cannot find the merge base, it says that committed changes were not checked. In JSON this is a `files_unchecked` notice.

## Output

Text prints one line per finding, such as `src/lib.rs:12:5: warning: indexing may panic [clippy/clippy::indexing_slicing]`: the path, line, column, severity, message, and `[tool/rule]`. Coding agents get JSON by default; pass `--output text` to see these lines.

Text also prints `N file(s) need changes. Apply them with: dx check --apply ...` when a phase finds changes. It ends with two lines on stderr. The first is the process summary, such as `dx: 1234 processes: 500 disk cache hit, 300 remote cache hit, 400 linux-sandbox, 34 worker.`. It lists the kinds in Bazel's order: disk cache hit, remote cache hit, internal, then the rest alphabetically. The total is the one Bazel reports. The kind counts can add up to more. The second is `dx: <total> actions, <executed> executed, <cached> cached (<local> local, <disk> disk, <remote> remote)`. `<remote>` counts remote cache hits. `<executed>` counts processes Bazel ran, locally or remotely.

Each phase also prints one line on stderr when it ends, such as `dx: phase test: 2m14s, 1234 processes: 1100 remote cache hit, 134 linux-sandbox`. It gives the phase's wall time (`12.3s`, `2m14s` or `1h02m03s`) and the process summary of the builds that phase ran. The phases are `generate`, `format`, `lint`, `typecheck` and the test phases, plus `rerun/format` and `rerun/generate` after `--apply`. Without `--apply`, format, lint and typecheck share one Bazel build. It prints as its own `build` line, such as `dx: phase build: 9m30s, 1234 processes: ...`, before the phase that started it, also when the build is cancelled. That line covers the build and the scope queries of the phases that join it. It also covers the tests when they run in that build. The lines of the phases that share it then show only their own work. The process part is left out when the phase ran no build.

When Bazel streams build events (`--bes_backend` and `--bes_results_url` are set), dx prints `dx: BES results: <url>` once, after the first build that reports it. The URL is `--bes_results_url` followed by the invocation id. dx never prints `--bes_header` values or a URL that holds credentials.

While a Bazel query runs that dx reads the output of, dx prints `dx: bazel query: still running, 1m00s` on stderr once a minute.

`--quiet` hides the findings summaries, the process summary, the action line, every phase line, the BES results line and the query heartbeat.

With `--accept-existing`, JSON has a `findings_accepted` event for each tool. It carries `tool`, `accepted` (a count) and `left`, a list of `reason` and `count`. dx checks up to three times and prints the events of the last check when it ends, not while it runs. `phases` has the phases of that last check.

JSON has one `command_started` and one `command_finished` event. `command_finished` and `phase_finished` carry `actions.processes` as `{"total": 1234, "by_kind": {"disk cache hit": 500, "linux-sandbox": 400}}`, the same counts as the process summary. It is absent when Bazel reports no processes. `command_finished` also carries `bes_url`, the BES results URL when there is one, and `phases`, one entry per phase in run order: `{"phase": "test", "duration_ms": 134000, "processes": {"total": 1234, "by_kind": {...}}}`. `processes` is that phase's own count and is absent when the phase ran no build. When Bazel reports them, the `build` entry also carries `configured_targets`, the number of targets and aspects the build configured without those Bazel had cached, `critical_path_ms`, the build's critical path, and `mnemonics`, up to five action mnemonics with the most CPU time: `[{"mnemonic": "Rustc", "cpu_ms": 412000, "executed": 37}]`. Each phase sits between `phase_started` and `phase_finished`. Its events carry `phase` and a `correlation` such as `check/format`. The verify phases after `--apply` use `verify/<phase>`. Without `--accept-existing`, JSON streams events while the command runs.

## Reports

`--report sarif=<dest>` writes one SARIF file with the `lint` and `typecheck` findings. Results carry `partialFingerprints`, `ruleIndex` and `fixes`. A phase that ran but left no readable SARIF is a `collection_failed` error and marks the report incomplete.

`--report lcov=<dest>` and `--report sources=<dest>` write the reports of the `coverage` phase, as in [`dx coverage`](coverage.md#reports). Without a `coverage` phase, they are not written.

`--report results=<dest>` writes the `results` report of the `test` or `coverage` phase, as in [`dx test`](test.md#results-report). A phase that runs no tests writes no file.

## Exit codes

| Code         | Meaning                                                                                                                                                                                                                                                                                                                                 |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                                                                                                                                                                                                                                |
| `1`          | A phase failed or found changes, `--accept-existing` left a finding that `--fail-on` fails on, a capture was lost, verification failed, a commit subject failed, a program mixes two dependency sets of one language, no target checks a file in scope, the change adds build output or a large file, or a report could not be written. |
| `2`          | Usage or scope error.                                                                                                                                                                                                                                                                                                                   |
| `3`          | Tests failed.                                                                                                                                                                                                                                                                                                                           |
| `4`          | The scope selected no tests.                                                                                                                                                                                                                                                                                                            |
| `36`         | `git` failed in the build output check, or dx could not read a path in the scope or create a temporary directory.                                                                                                                                                                                                                       |
| Bazel's code | The phase that stopped the run keeps Bazel's code.                                                                                                                                                                                                                                                                                      |

The `test` and `coverage` phases keep Bazel's code:

- `3` with complete results means tests failed.
- `3`, `36` or `1` with incomplete results means the phase is incomplete.
- `2` and `4` mean the scope selected no runnable tests.
