# `dx check`

Use `dx check` to find and fix generated-file drift, formatting, lint and type errors in one run before you push.

```sh
dx check //pkg/...
dx check --affected --coverage --report lcov=lcov.info
dx check --apply //pkg/...
dx check --diff //pkg/...
dx check --output json --report sarif=out.sarif //pkg/...
dx check --affected --report results=results.json
```

`dx check` runs `dx generate`, `dx format`, `dx lint` and `dx typecheck` in that order. By default it only reports. `--apply` writes the fixes, then checks again without writing.

## When to use

Locally, run `dx check` on the paths you changed:

```sh
dx check --apply //pkg/...
```

In a CI pull request job, run `dx check --affected`.

## Usage

```text
dx check [--here] [--coverage] [--affected [--plan-only] [--lint-scope direct|closure]] [--apply] [--diff] [--unsafe] [--include-edits] [--max-findings <n>] [--fail-on info|warning|error] [--report sarif|lcov|sources|results=<dest>] [scope...] [-- bazel-options...]
```

Args after `--` go to Bazel.

## Flags

| Flag | What it does |
| --- | --- |
| `--apply` | Write fixes, then verify with a read-only check. |
| `--diff` | Print the edits as a patch. |
| `--unsafe` | With `--apply` or `--diff`, also include fixes the tools mark unsafe. Without either, exits `2`. The read-only check after `--apply` runs without it. |
| `--here` | Use the current directory tree: `//path/...`, or `//...` at the workspace root. |
| `--affected` | Only targets affected by changes since the last run of the same command (for CI PR jobs). Runs only their tests in the last phase. |
| `--coverage` | With `--affected` or the whole `//...` scope, run the tests that take coverage under coverage. With a narrower scope, `--here` or `--apply`, exits `2`. |
| `--plan-only` | With `--affected`: print the affected plan and exit `0` without building, linting or testing. Without `--affected`, exits `2`. |
| `--lint-scope direct\|closure` | With `--affected`: the lint phase adds the direct dependents (`direct`, the default) or every dependent (`closure`). Without `--affected`, exits `2`. |
| `--fail-on info\|warning\|error` | Fail on findings of this severity or worse. Applies to `format`, `lint` and `typecheck`. |
| `--include-edits` | Add full edits to JSON change records. Needs `--output json`. |
| `--max-findings <n>` | Print at most `n` findings per tool in JSON output. Default `50`. `0` means no limit. Needs `--output json`. |
| `--report sarif=<dest>` | Merge the `lint` and `typecheck` findings into one SARIF file. Repeatable. `-` (stdout) is rejected. |
| `--report lcov=<dest>` | With `--coverage`, write the lcov report of the coverage phase. Without `--coverage`, exits `2`. |
| `--report sources=<dest>` | With `--coverage`, write the coverage sources report of the coverage phase. Without `--coverage`, exits `2`. |
| `--report results=<dest>` | Write the test results of the `test` phase, with each test's time, shard, size and timeout. With the `coverage` phase, its results go to `<dest>` with `.coverage` before the extension. Not written when no tests run. `-` (stdout) is rejected. |
| `-o, --output text\|json` | Choose the output format. |
| `--workspace <dir>` | Use this workspace directory. |
| `-q, --quiet` | Hide summaries, phase lines and the BES results line. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

## Scopes

A scope picks what to check. Pass a label such as `//pkg:target` (one Bazel target), a pattern such as `//pkg/...` (every target in `pkg` and below), or a workspace file or directory. With no scope, dx checks `//...`, every target in the workspace.

- `--here` uses the current directory tree.
- `--affected` uses the targets whose files changed since the last run of the same command, plus the targets that depend on them and the targets that run did not see pass. It is for CI pull request jobs. Targets tagged `manual` are left out unless you name them. A changed file no target uses, such as a README, selects nothing. See [Scope defaults](scope-defaults.md#--affected) for what each kind of change selects. The format phase uses only the targets that read a changed file. The lint phase adds the targets that depend on them directly. It adds every target that depends on them with `--lint-scope closure` or when a dependency version changes. The format, lint and typecheck phases leave out `filegroup`, `genquery`, `genrule`, `starlark_doc_extract` and `test_suite` targets, which report no findings. A format, lint or typecheck phase with no affected targets prints `no affected targets` and runs nothing. A package that fails to load is left out of the affected targets and listed under `skipped_packages` in the `--output=json` `affected` result, and dx prints one `dx: warning: skipped ... packages that fail to load` line. The run fails only when a changed file is in such a package.
- `--here` does not combine with scopes or `--affected`.
- `--affected` with scopes keeps only the affected targets inside them.
- With nothing affected, dx prints `no affected targets`, runs no phase, and exits `0`. With `--diff`, that line goes to stderr and stdout stays empty.
- The generate phase writes only the `BUILD` files of packages in scope. A file or `//pkg:target` is its own package. `//pkg/...` or a directory is the tree under it. `--affected` is the directories of the changed files, without those `.bazelignore` or a `# gazelle:exclude` directive leaves out, unless the change is in a lock set's directory, whose `<set>_lock_check` target is still generated; when none is left, the phase is skipped.
- A file path that no target uses selects nothing for the format, lint and typecheck phases: each prints `no affected targets` and the command exits `0` if nothing else fails. Other files in the same scope are still checked.
- A file selects the targets that use it. A target tagged `manual` that uses the file only through an aspect, such as a lint tool, is left out unless no other target uses the file.
- A `# gazelle:exclude` directive stops Gazelle from generating rules in the directory, but not from checking its `BUILD`, `.bzl`, and `MODULE.bazel` files: the package that declares the directive lists them in its `corpus_starlark` target, so they are formatted and linted like any other Starlark file. A directory in `.bazelignore` is not covered. A package that is listed this way needs `exports_files` for those files, and Bazel names the missing one when it is not exported.
- With `--affected`, the other phases write only the changed files and the `BUILD` file of each one's package. A fix to any other file is refused as `outside_scope`.

Read [Scope defaults](scope-defaults.md) for details.

## Phases

- Every phase runs, even after an earlier phase reports findings. The run still exits nonzero.
- Each lock that a rules_dx lock step writes, `<ecosystem>.lock.json`, `pubspec.lock` and a dx-written `maven_install.json`, has a `<set>_lock_check` target that `dx generate --apply` adds. Building it compares the lock with its manifest, offline, as a Bazel validation action, so `dx check`, `dx build` and `bazel build` of a scope that reaches it fail on a stale or missing lock with `lock of <set> is stale; run dx generate --apply`. A `maven_install.json` that rules_jvm_external pins is skipped. A `pubspec.lock` or `maven_install.json` without the dx marker is stale until one `dx generate --apply`. When the scope reaches the workspace root, `generate` also runs `bazel mod deps --lockfile_mode=update` and compares `MODULE.bazel.lock` with the result. A stale `MODULE.bazel.lock` prints `dx: MODULE.bazel.lock is stale; run dx generate --apply`, fails the run, and is left as it was. `--apply` writes the refreshed lock. With a current `MODULE.bazel.lock`, `generate` then runs `bazel mod tidy`: without `--apply` a `MODULE.bazel` that it would rewrite prints `dx: MODULE.bazel is not tidy: bazel mod tidy rewrites it; run dx generate --apply`, fails the run, and is restored; `--apply` keeps the tidied file and then refreshes the lock.
- Without `--apply`, `format`, `lint` and `typecheck` share one Bazel build, also with `--affected`. Each phase still reports only its own targets, findings and exit code.
- A check of `//...`, or an `--affected` check whose changes select `//...`, reads the Bazel server's heap ceiling with `bazel info max-heap-size`. Below 16 GB, or when Bazel does not report it, dx passes `--notrack_incremental_state --nokeep_state_after_build --discard_analysis_cache` to every phase after `generate`, so a phase does not keep the analysis of the phases before it and drops its own analysis once execution starts. A plain `dx check` runs `generate` without them, so it reuses the packages an earlier Bazel command on the same server loaded. At 16 GB or more, dx passes none of them, so Bazel keeps its analysis cache and a rerun on the same server reuses it. In a [`dx worktree`](worktree.md) slot, a larger `DX_BUILD_SLOT_MEMORY` gives the slot a larger heap.
- The run stops when the scope is bad, `generate` fails, Bazel cannot run, or you cancel.
- With `--apply`, the run also stops when a phase fails to compile. The remaining phases are skipped.
- With `--apply`, dx runs `generate` again after `typecheck` when a phase wrote a file.
- A check of `//...` ends with a `test` phase that runs every test. `--affected` narrows it to the affected tests. A check of a narrower scope has no `test` phase. `--apply` skips it. See [Scope defaults](scope-defaults.md#--affected).
- With `--coverage`, a `coverage` phase runs each affected test, or with `//...` every test, that takes coverage once, under coverage. The `test` phase runs only the tests tagged `no-coverage`, `dx-no-coverage-collector`, `manual` or `resources:nested_bazel:1`. No test runs in both phases.
- Bazel throws away its analysis cache, the configured targets it keeps between commands, when coverage turns on. The `coverage` phase passes `--allow_analysis_cache_discard`, so this switch does not fail the phase when you pass `--allow_analysis_cache_discard=false`. Any other changed option still fails it with `bazel_analysis_discarded`.
- The `coverage` phase applies the minimums in `dx.toml [coverage]`, the same gate `dx coverage` applies. The changed-line minimum compares against the same base as `--affected`. See [Coverage minimums](build-test-coverage.md#coverage-minimums).
- A `test` or `coverage` phase with no tests is skipped.
- The `test` and `coverage` phases print a failed test as soon as it finishes, with the last 40 lines of its `test.log`, as in [`dx test`](build-test-coverage.md#output). They print `dx: <phase>: <finished>/<total> tests finished, <failed> failed, <elapsed>` on stderr every 60 seconds.
- When you cancel a `test` or `coverage` phase, dx prints the count line and `dx: <phase>: not finished: <labels>` on stderr.
- A failed run ends with a `dx: phases:` line on stderr.

### Commit messages

Set this in `dx.toml` to lint commit subjects:

```toml
[check]
commits = "conventional"
```

Then `dx check --affected` checks every commit subject since the merge base of `HEAD` with `[affected] base` in `dx.toml`, else the default branch. Each subject that is not a conventional commit is a `warning` with its sha, and the run exits `1`. Merge commits are skipped. The check runs even when nothing is affected. It does not run under `--apply`. Without the key, it is off.

### Released patch fixes

In a workspace with `patches/upstream.py`, as in rules_dx itself, `dx check --affected` reads the `Upstream:` line of each patch of a `single_version_override` whose version changed since the baseline. It runs `//patches:upstream` for them. A patch whose upstream fixes are all in a release at or below the new version is a `warning`, and the run exits `1`. When `//patches:upstream` cannot run, dx prints a warning and goes on. It does not run under `--apply`.

### Build output check

Before any phase, `dx check` fails when your change adds build output or a large file:

- a new file under `target/`, `node_modules/`, `__pycache__/`, `.gradle/`, or a top-level `bazel-*` directory;
- a new `bazel-*` symlink in any directory;
- a new file under a `build/` directory that has no `BUILD`, `BUILD.bazel`, `pom.xml`, `CMakeLists.txt`, `build.gradle`, `Cargo.toml`, `package.json`, `go.mod` or `pyproject.toml` in it. A `build/` directory is kept when the `Cargo.toml` beside it sets `build = "build/..."`;
- a changed file over 1 MiB. Lock files such as `MODULE.bazel.lock` are exempt.

To keep such a path, list it in `dx.toml`. An entry ending in `/` keeps everything under that directory:

```toml
[large_files]
allow = ["assets/video.mp4", "testdata/big/"]
```

A path the check finds fails the run with `build_output_in_change` and exit `1`, before Bazel starts. When `git` fails, dx exits `2` with `build_output_git_failed`. Outside a Git checkout, this check is skipped.

## Output

Text prints one line per finding, such as `src/lib.rs:12:5: warning: indexing may panic [clippy/clippy::indexing_slicing]`: the path, line, column, severity, message, and `[tool/rule]`. Coding agents get JSON by default; pass `--output text` to see these lines.

Text also prints `N file(s) need changes. Apply them with: dx check --apply ...` when a phase finds changes. It ends with two lines on stderr. The first is the process summary, such as `dx: 1234 processes: 500 disk cache hit, 300 remote cache hit, 400 linux-sandbox, 34 worker.`. It lists the kinds in Bazel's order: disk cache hit, remote cache hit, internal, then the rest alphabetically. The total is the one Bazel reports. The kind counts can add up to more. The second is `dx: <total> actions, <executed> executed, <cached> cached (<local> local, <disk> disk, <remote> remote)`. `<remote>` counts remote cache hits. `<executed>` counts processes Bazel ran, locally or remotely.

Each phase also prints one line on stderr when it ends, such as `dx: phase test: 2m14s, 1234 processes: 1100 remote cache hit, 134 linux-sandbox`. It gives the phase's wall time (`12.3s`, `2m14s` or `1h02m03s`) and the process summary of the builds that phase ran. The phases are `generate`, `format`, `lint`, `typecheck` and the test phases, plus `rerun/generate` after `--apply`. Without `--apply`, format, lint and typecheck share one Bazel build. It prints as its own `build` line, such as `dx: phase build: 9m30s, 1234 processes: ...`, before the phase that started it. That line covers the build and the scope queries of the phases that join it. The format, lint and typecheck lines show only their own work. The process part is left out when the phase ran no build.

When Bazel streams build events (`--bes_backend` and `--bes_results_url` are set), dx prints `dx: BES results: <url>` once, after the first build that reports it. The URL is `--bes_results_url` followed by the invocation id. dx never prints `--bes_header` values or a URL that holds credentials.

While a Bazel query runs that dx reads the output of, dx prints `dx: bazel query: still running, 1m00s` on stderr once a minute.

`--quiet` hides the process summary, the action line, every phase line, the BES results line and the query heartbeat.

JSON has one `command_started` and one `command_finished` event. `command_finished` and `phase_finished` carry `actions.processes` as `{"total": 1234, "by_kind": {"disk cache hit": 500, "linux-sandbox": 400}}`, the same counts as the process summary. It is absent when Bazel reports no processes. `command_finished` also carries `bes_url`, the BES results URL when there is one, and `phases`, one entry per phase in run order: `{"phase": "test", "wall_ms": 134000, "processes": {"total": 1234, "by_kind": {...}}}`. `processes` is that phase's own count and is absent when the phase ran no build. When Bazel reports them, the `build` entry also carries `critical_path_ms`, the build's critical path, and `mnemonics`, up to five action mnemonics with the most CPU time: `[{"mnemonic": "Rustc", "cpu_ms": 412000, "executed": 37}]`. Each phase sits between `phase_started` and `phase_finished`. Its events carry `phase` and a `correlation` such as `check/format`. The verify phases after `--apply` use `verify/<phase>`. JSON streams events while the command runs.

## Reports

`--report sarif=<dest>` writes one SARIF file with the `lint` and `typecheck` findings. Results carry `partialFingerprints`, `ruleIndex` and `fixes`. A phase that ran but left no readable SARIF is a `collection_failed` error and marks the report incomplete.

`--report lcov=<dest>` and `--report sources=<dest>` write the reports of the `coverage` phase, as in [`dx coverage`](build-test-coverage.md). Without a `coverage` phase, they are not written.

`--report results=<dest>` writes the `results` report of the `test` phase, as in [`dx test`](build-test-coverage.md#reports). The `coverage` phase writes its own file next to it, named with `.coverage` before the extension. A phase that runs no tests writes no file.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | A phase failed or found changes, a capture was lost, verification failed, a commit subject failed, the change adds build output or a large file, or a report could not be written. |
| `2` | Usage or scope error, or `git` failed in the build output check. |
| Bazel's code | The phase that stopped the run keeps Bazel's code. |

The `test` and `coverage` phases keep Bazel's code:

- `3` with complete results means tests failed.
- `3` or `1` with incomplete results means the phase is incomplete.
- `2` and `4` mean the scope selected no runnable tests.
