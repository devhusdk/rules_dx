# `dx check`

Use `dx check` to find and fix generated-file drift, formatting, lint and type errors in one run before you push.

```sh
dx check //pkg/...
dx check --coverage --report lcov=lcov.info
dx check --apply //pkg/...
dx check --diff //pkg/...
dx check --output json --report sarif=out.sarif //pkg/...
dx check --report results=results.json
```

`dx check` runs `dx generate`, `dx format`, `dx lint` and `dx typecheck` in that order. By default it only reports. `--apply` writes the fixes, then checks again without writing.

## When to use

Locally, run `dx check` on the paths you changed:

```sh
dx check --apply //pkg/...
```

## Usage

```text
dx check [--here] [--coverage] [--apply] [--diff] [--unsafe] [--include-edits] [--max-findings <n>] [--fail-on info|warning|error] [--report sarif|lcov|sources|results=<dest>] [scope...] [-- bazel-options...]
```

Args after `--` go to Bazel.

## Flags

| Flag | What it does |
| --- | --- |
| `--apply` | Write fixes, then verify with a read-only check. |
| `--diff` | Print the edits as a patch. |
| `--unsafe` | With `--apply` or `--diff`, also include fixes the tools mark unsafe. Without either, exits `2`. The read-only check after `--apply` runs without it. |
| `--here` | Use the current directory tree: `//path/...`, or `//...` at the workspace root. |
| `--coverage` | With the whole `//...` scope, run the tests that take coverage under coverage. With a narrower scope, `--here` or `--apply`, exits `2`. |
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
- `--here` does not combine with scopes.
- The format, lint and typecheck phases leave out `filegroup`, `genquery`, `genrule`, `starlark_doc_extract` and `test_suite` targets, which report no findings.
- With a scope narrower than `//...`, a check adds the tools of a language only when a target in scope takes a file of that language as a source. A file that a target lists only in `data` or `compile_data`, such as a test fixture, does not count. Neither does a file that only a `filegroup` or a `genrule` in scope holds. A source of a target that the checks also visit, through `crate` or `aspect_hints`, does count. When Bazel cannot load the scope, dx uses every file in the scope's packages instead. dx keeps the answers of those queries in `.dx/local/query_memo` and asks Bazel again when a workspace file, an option or the environment changes.
- The set of languages whose tools dx fetches only grows. A check uses the languages of its scope plus every language that an earlier check in the same worktree used. `dx test`, `dx build` and every other Bazel command that dx runs pass the same set, so a later command does not fetch the tools again or analyze the workspace again. `dx clean` empties the set. A new worktree of a `dx worktree` pool starts with the set of the pool's last check. Languages that the running dx does not ship, such as one recorded on another branch, are dropped from the set.
- The generate phase writes only the `BUILD` files of packages in scope. A file or `//pkg:target` is its own package. `//pkg/...` or a directory is the tree under it.
- A path that dx cannot check fails the run with exit `2` before the format, lint and typecheck phases, also when other paths in the scope can be checked. A file that no target uses reports `no_owner`. A directory with no `BUILD` file in it or below it reports `invalid_scope`. The message names the path. With `--apply`, the generate phase first writes the `BUILD` files, so a new source file that it adds to a target is checked in the same run.
- A file selects the targets that use it. dx reports every finding of those targets, also in their other files, and `--apply` writes those fixes. A target tagged `manual` that uses the file only through an aspect, such as a lint tool, is left out unless no other target uses the file.
- A `# gazelle:exclude` directive stops Gazelle from generating rules in the directory, but not from checking its `BUILD`, `.bzl`, and `MODULE.bazel` files: the package that declares the directive lists them in its `corpus_starlark` target, so they are formatted and linted like any other Starlark file. A directory in `.bazelignore` is not covered. A package that is listed this way needs `exports_files` for those files, and Bazel names the missing one when it is not exported.

Read [Scope defaults](scope-defaults.md) for details.

## Phases

- Every phase runs, even after an earlier phase reports findings. The run still exits nonzero.
- Each lock that a rules_dx lock step writes, `<ecosystem>.lock.json`, `pubspec.lock` and a dx-written `maven_install.json`, has a `<set>_lock_check` target that `dx generate --apply` adds. Building it compares the lock with its manifest, offline, as a Bazel validation action, so `dx check`, `dx build` and `bazel build` of a scope that reaches it fail on a stale or missing lock with `lock of <set> is stale; run dx generate --apply`. A `maven_install.json` that rules_jvm_external pins is skipped. A `pubspec.lock` or `maven_install.json` without the dx marker is stale until one `dx generate --apply`. When the scope reaches the workspace root or a Cargo manifest or lock, `generate` also runs `bazel mod tidy --lockfile_mode=error`, which evaluates only the module extensions that your `MODULE.bazel` uses, so a check does not fetch the modules whose extensions only your dependencies use. A stale `MODULE.bazel.lock` prints `dx: MODULE.bazel.lock is stale; run dx generate --apply`, fails the run, and is left as it was. At the workspace root, a `MODULE.bazel` that tidy would rewrite prints `dx: MODULE.bazel is not tidy: bazel mod tidy rewrites it; run dx generate --apply`, fails the run, and is restored. `--apply` keeps the tidied file at the root, then runs `bazel mod deps --lockfile_mode=update`, which evaluates every module extension, and writes the refreshed lock.
- Without `--apply`, `format`, `lint` and `typecheck` share one Bazel build. Each phase still reports only its own targets, findings and exit code.
- A check of `//...` reads the Bazel server's heap ceiling with `bazel info max-heap-size`. Below 8.5 GB, when Bazel does not report it, or in CI (`CI` is `true`, `1` or `yes`), dx passes `--notrack_incremental_state --nokeep_state_after_build --discard_analysis_cache` to every phase after `generate`, so a phase does not keep the analysis of the phases before it and drops its own analysis once execution starts. A plain `dx check` runs `generate` without them, so it reuses the packages an earlier Bazel command on the same server loaded. Otherwise dx passes none of them, so Bazel keeps its analysis cache and a rerun on the same server reuses it. The default 8 GiB heap of a [`dx worktree`](worktree.md) slot is large enough.
- The run stops when the scope is bad, `generate` fails, Bazel cannot run, or you cancel.
- With `--apply`, the run also stops when a phase fails to compile. The remaining phases are skipped.
- With `--apply`, dx runs `generate` again after `typecheck` when a phase wrote a file.
- A check of `//...`, named or by default, ends with a `test` phase that runs every test. A check of a narrower scope has no `test` phase. `--apply` skips it.
- With `--coverage`, a `coverage` phase runs every test that takes coverage once, under coverage. The `test` phase runs only the tests tagged `no-coverage`, `dx-no-coverage-collector`, `manual` or `resources:nested_bazel:1`, and builds only what they need. The `coverage` phase builds every other target. No test runs in both phases.
- Bazel throws away its analysis cache, the configured targets it keeps between commands, when coverage turns on. The `coverage` phase passes `--allow_analysis_cache_discard`, so this switch does not fail the phase when you pass `--allow_analysis_cache_discard=false`. Any other changed option still fails it with `bazel_analysis_discarded`.
- The `coverage` phase applies the minimums in `dx.toml [coverage]`, the same gate `dx coverage` applies. The changed-line minimum compares against the merge base of `HEAD` with `[git] base` in `dx.toml`, else the default branch. See [Coverage minimums](build-test-coverage.md#coverage-minimums).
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

Then `dx check` checks every commit subject since the merge base of `HEAD` with `[git] base` in `dx.toml`, else the default branch. Each subject that is not a conventional commit is a `warning` with its sha, and the run exits `1`. Merge commits are skipped. When `[git] base` is set but is not in the Git history, or the clone is shallow, the run fails with `commits_unavailable` and exits `1`. Without `[git] base`, a checkout with no Git history or no merge base skips the check. It does not run under `--apply`. Without the key, it is off.

### Released patch fixes

In a workspace with `patches/upstream.py`, as in rules_dx itself, `dx check` reads the `Upstream:` line of each patch of a `single_version_override` whose version changed since the merge base of `HEAD` with `[git] base` in `dx.toml`, else the default branch. It runs `//patches:upstream` for them. A patch whose upstream fixes are all in a release at or below the new version is a `warning`, and the run exits `1`. When `//patches:upstream` cannot run, dx prints a warning and goes on. It does not run under `--apply`.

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
