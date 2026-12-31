# `dx check`

Use `dx check` to find and fix generated-file drift, formatting, lint and type errors before you push.

```sh
dx check //pkg/...
dx check --apply //pkg/...
dx check --diff //pkg/...
dx check --coverage --report lcov=lcov.info
dx check --accept-existing //pkg/...
dx check --output json --report sarif=out.sarif //pkg/...
```

It runs `dx generate`, `dx format`, `dx lint` and `dx typecheck`, and with no scope (or `//...`) every test. `--apply` writes the fixes, checks again and runs no tests. When a run fails and `--apply` can help, the output ends with a `next:` line.

## Run it in CI without installing dx

`bazel build` and `bazel test` don't run dx's formatters, linters or type checkers. In a repo where you ran [`dx init --apply`](init.md), add this to CI:

```sh
bazel run @rules_dx//dx/launch:dx -- check //...
```

It runs the tests too, so you need no separate `bazel test`. Everything after the first `--` goes to dx; put Bazel flags after a second `--`.

## Accept the findings you have now

In a repo with many findings, accept them once. Afterwards only new ones fail:

```sh
dx check --apply
dx check --accept-existing
dx check
```

`--accept-existing` writes an ignore comment with a reason for each finding, even without `--apply`. Preview it with `--diff`, or give your own reason with `--reason`:

```python
import os  # noqa: F401 accepted as existing by dx
```

dx ends with a line per tool, such as `ruff: accepted 3, left 1 (...)`, saying why any are left: syntax and compile errors, tools dx can't write ignores for yet, unformatted, untracked, generated or vendored files, and notebooks. Fix those, [write the ignore yourself](quality.md#silence-one-finding) or [turn the tool off](quality.md#choose-tools). If you cancel, your files are restored. Tests and the commit check don't run.

## Usage

```text
dx check [--offline] [--here] [--coverage] [--no-coverage-min] [--apply] [--diff] [--unsafe] [--accept-existing] [--reason <text>] [--include-edits] [--max-findings <n>] [--fail-on info|warning|error] [--report sarif|lcov|sources|results=<dest>] [scope...] [-- bazel-options...]
```

## Flags

| Flag                             | What it does                                                                                                              |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `--apply`                        | Write fixes, then verify.                                                                                                 |
| `--diff`                         | Print the edits as a patch.                                                                                               |
| `--unsafe`                       | With `--apply` or `--diff`, include fixes the tools mark unsafe.                                                          |
| `--accept-existing`              | Write an ignore for each current finding. Not with `--apply`, `--coverage`, `--offline`, `--report` or `--unsafe`.        |
| `--reason <text>`                | The reason for those ignores.                                                                                             |
| `--here`                         | Use the current directory tree.                                                                                           |
| `--offline`                      | Use only what earlier runs downloaded. [`dx fetch`](fetch.md) doesn't download quality tools. Not with `--apply`.         |
| `--coverage`                     | With `//...`, run the tests under coverage. Not with `--apply`, `--here` or a narrower scope.                             |
| `--no-coverage-min`              | With `--coverage`, report a miss of `coverage_min` without failing.                                                       |
| `--fail-on info\|warning\|error` | Fail on this severity or worse in `format`, `lint` and `typecheck`.                                                       |
| `--include-edits`                | Add full edits to JSON changes.                                                                                           |
| `--max-findings <n>`             | Findings per tool in JSON. Default `50`, `0` for all.                                                                     |
| `--report <kind>=<dest>`         | `sarif` (lint and typecheck findings, repeatable), `lcov` and `sources` (need `--coverage`), or `results` (test results). |

The [global flags](README.md) work too. There is no `--platform`, `--debug` or `--release`: checks build for your machine. Use [`dx lint --hosts`](quality.md#lint-for-other-hosts) for others, [`dx lint --online`](quality.md#flags) to check external links, and `dx format --apply --offline` or `dx lint --apply --offline` to fix offline.

## Scopes

A scope is a label such as `//pkg:target`, a pattern such as `//pkg/...` (everything in `pkg` and below), a file or a directory. The default is `//...`, every target. `--here` uses the current directory tree and takes no other scope. See [Scope defaults](scope-defaults.md).

- A file selects the targets in its package that use it, and their findings in all their files are reported.
- A file no target uses fails with `no_owner`, and a directory without a `BUILD` file with `invalid_scope`, both exit `2`. With `--apply`, `generate` runs first, so new files are picked up.
- A file that no selected target checks, or that no target supports on your platform, gets a `files_unchecked` warning, which alone doesn't fail a file scope.
- With `//...`, a pattern or a directory, dx exits `1` when a source file it knows how to check is in no target, so run `dx generate --apply`. A file only in `data`, a `genrule` or a plain `filegroup` counts as unchecked. A `filegroup` tagged `no-format`, `no-lint` and `no-typecheck` opts its files out. If the root `BUILD` file loads nothing from `@rules_dx`, dx only prints these files and doesn't fail for them.
- dx also fails on a dx target in scope whose sources it [cannot read](generate.md#output). With `//...`, it fails on an [unused `resolve` line](generate.md#unused-directives) and, without `--apply`, on `mixed_dependency_sets`: one program using two [dependency sets of a language](dependency-sets.md#keep-one-set-per-program).
- Only dx rules are checked. Other targets get a `targets_skipped` note, which doesn't change the exit code.
- To turn a command off for one target, tag it `no-format`, `no-lint` or `no-typecheck`. Targets tagged `manual` are checked only when you name them.
- To leave a directory out, add it to `ignore_directories` in `REPO.bazel`; `# gazelle:exclude` doesn't.

## Phases

- All phases run even after one finds something. The run stops early only for a bad scope, a failed `generate`, a Bazel failure, cancel, or with `--apply` a compile failure.
- A stale dependency lock fails with `lock of <set> is stale; run dx generate --apply`. A stale `MODULE.bazel.lock` fails too, as does an untidy root `MODULE.bazel` when the scope reaches the workspace root. `--apply` fixes both.
- With `--apply`, dx removes [unused dependencies](generate.md#targets-you-name-yourself) and reruns `format` and `generate` when a later phase wrote files.
- A check of `//...` ends with a `test` phase, or with `--coverage` a `coverage` phase that applies the [coverage minimums](coverage.md#coverage-minimums). Failed tests print as they finish, as in [`dx test`](test.md#output). Pass `--test_tag_filters` after `--` to leave tests out.
- On a check of `//...` in CI, dx drops the analysis cache between phases to save memory. The next run then analyzes everything again.
- On your machine, dx keeps the cache when the Bazel server's maximum heap is at least 1.5 GB plus 100 KB for each target in `//...`, or at least 8.5 GB. It counts targets with `bazel query //...`. If the query fails, dx drops the cache. The default heap is a quarter of your RAM. To raise it, add `startup --host_jvm_args=-Xmx6g` to `.bazelrc`.
- [`DX_STOP_AT`](README.md) makes each phase report what finished and fail.

### Commit messages

```starlark
dx.settings(commits = "conventional")
```

`dx check` then warns about each commit subject since the merge base with the default branch that is not a conventional commit, and exits `1`. Merge commits are skipped. A shallow clone without a merge base fails with `commits_unavailable`. Any other checkout without Git history or a merge base skips this check. It doesn't run with `--apply`.

### Released patch fixes

In a workspace with `patches/upstream.py` (such as rules_dx), `dx check` warns when a version you bumped already contains the upstream fix of one of your patches, and exits `1`. It doesn't run with `--apply`.

### Build output check

Before any phase, `dx check` fails with `build_output_in_change` when your change adds:

- a file under `target/`, `node_modules/`, `__pycache__/`, `.gradle/`, `.venv/`, `.dart_tool/`, a top-level `bazel-*` directory, or a `build/` directory with no build file in it that held no tracked file before your change;
- a `bazel-*` symlink;
- a changed file over 1 MiB (lock files are exempt).

To keep one, list it:

```starlark
dx.settings(allowed_large_files = ["assets/video.mp4", "testdata/big/"])
```

It is skipped outside Git. Without a merge base, committed changes aren't checked, and dx says so.

## Output

One line per finding, then `N file(s) need changes. Apply them with: dx check --apply ...`:

```text
src/lib.rs:12:5: warning: indexing may panic [clippy/clippy::indexing_slicing]
```

On stderr, each phase prints a line such as `dx: phase test: 2m14s, 1234 processes: ...`, then a process and action summary and, when Bazel streams build events, `dx: BES results: <url>`. `--quiet` hides these. A failed run ends with `dx: phases:`. Coding agents get JSON by default; pass `--output text` for these lines.

With `--output json` there is one `command_started` and `command_finished`, and `phase_started`/`phase_finished` around each phase, whose events carry `phase` and a `correlation` such as `check/format` (`verify/<phase>` after `--apply`). `command_finished` carries `phases` (`phase`, `duration_ms`, `processes`, and for builds `configured_targets`, `critical_path_ms` and `mnemonics`), `actions.processes` and `bes_url`. `--accept-existing` adds a `findings_accepted` event per tool with `accepted` and `left`.

## Reports

`--report sarif=<dest>` writes one SARIF file with `lint` and `typecheck` findings. `lcov` and `sources` are the [coverage reports](coverage.md#reports), and `results` the [test results report](test.md#results-report). A phase that doesn't run writes no file. `-` is rejected for `sarif` and `results`.

## Exit codes

| Code         | Meaning                                                                                                                                   |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                                  |
| `1`          | A phase failed or found changes, a finding was left, an unchecked file, build output, a commit subject, or a report could not be written. |
| `2`          | Usage or scope error.                                                                                                                     |
| `3`          | Tests failed.                                                                                                                             |
| `4`          | The scope selected no tests.                                                                                                              |
| `36`         | `git` failed in the build output check, or dx could not read a path or create a temporary directory.                                      |
| Bazel's code | The phase that stopped the run keeps Bazel's code. `3`, `36` or `1` with incomplete test results means the phase is incomplete.           |
