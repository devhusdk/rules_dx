# Contributing

This page helps you change rules_dx and get your change merged. You run everything with `dx`, which calls Bazel to build and test the repo from your checkout's own source.

Read [AGENTS.md](AGENTS.md) before you change code, and the [layout rules](docs/design/layout.md) before you add or move a language.

## Make a change

1. Make a branch:

   ```sh
   git switch -c <branch>
   ```

2. Edit, and update tests and user docs when behaviour changes. Don't hand-edit generated files.

3. Fix what can be fixed, then test what you changed. Pass files, directories or labels (a label names one target, such as `//cli/cli:dx`):

   ```sh
   dx check --apply <paths>
   dx test <paths>
   ```

4. Check that generated files are current, run the check once more, and open the pull request:

   ```sh
   bazel run //dx:generate_check
   dx check <paths>
   ```

Warnings count as errors. Library crates return typed errors; only binaries turn them into exit codes. `dx test //...` runs everything, which takes a long time.

### Work in a slot

A slot is a second checkout with its own branch and Bazel server, to keep a change or an agent apart from your clone:

```sh
cd "$(dx worktree add <branch> --path-only)"
```

Follow the same steps there, then free it:

```sh
dx worktree release
```

## What CI runs

A pull request starts no check. Run the tests that matter most for your change with `dx check` and `dx test`, then merge. `main` is checked after the merge. Use [`/evidence`](#run-tests-on-another-platform) for what needs Windows.

`ci.yml` checks `main` every two hours on Linux and Windows. It calls [`reusable-consumer.yml`](.github/workflows/reusable-consumer.yml), the workflow we give users ([GitHub CI](docs/github-ci.md)), and runs `dx check` on Windows without symlinks. It skips a commit that already had a full run.

```sh
gh workflow run ci.yml                                                 # full run of main now
gh workflow run ci.yml --ref <branch> -f targets=//pkg/...             # targets on Windows x86_64
gh workflow run ci.yml -f platform=macos_arm64 -f targets=//pkg/...    # targets on another host
```

## Run tests on another platform

`evidence.yml` runs tests on macOS or Windows. If you can't dispatch workflows, submit a pull request review whose first line is:

```text
/evidence platforms=["macos_arm64"] task=test scope=//pkg/...
```

It replies with the run URL. The pull request must come from a branch of this repository and have no merge conflict. The result is the commit status `evidence/<platform>/<task>/<scope>`:

```sh
gh api repos/devhusdk/rules_dx/commits/<sha>/status --jq '.statuses[] | [.context, .state] | @tsv'
```

Add `windows_symlinks=off` to run Windows hosts without symlinks, which needs no Developer Mode:

```text
/evidence platforms=["windows_x86_64","windows_arm64"] task=test scope=//pkg/... windows_symlinks=off
```

The status name then ends in `/windows-symlinks-off`.

## Solve a conflict in the lock

When a merge stops on `MODULE.bazel.lock`, solve the other conflicts first, then take either side and write it again:

```bash
git checkout --theirs MODULE.bazel.lock
dx update --apply
git add MODULE.bazel.lock
```

## Use the remote cache

`.bazelrc` names the BuildBuddy cache. Store your API key once per machine and every checkout and slot uses it:

```sh
(umask 077; mkdir -p ~/.config/dx/remote-cache; read -rs key; printf '%s\n' "$key" > ~/.config/dx/remote-cache/remote.buildbuddy.io)
dx status --all
```

dx also reads `BUILDBUDDY_API_KEY` and `~/.config/buildbuddy/key`. The `remote_cache` line of `dx status --all` shows which key it used and the last build's cache hits. See [Remote cache](docs/remote-cache.md).

Never put the key in an rc file, and never pass `--announce_rc`.

## Work in a cloud container

For a fresh Linux checkout, such as a cloud agent:

1. Install Bazelisk as `bazel` and the global `dx` (or run `bazel run //cli/cli:dx -- --version` once). Put `dx --version` in the environment's setup script, if it has one. For the remote cache, set a read-only key in `BUILDBUDDY_API_KEY` and `DX_REMOTE_CACHE_READ_ONLY=1`, and allow `remote.buildbuddy.io`.

   With the read-only cache, the first build takes about 70 seconds on 4 CPUs and 15 GB of memory. Without it, about 9 minutes on 4 CPUs and 8 GB, with about 7 GB of disk.

   The first run needs `github.com`, `release-assets.githubusercontent.com` and `bcr.bazel.build`. If one is blocked, `dx` names it. Source archives fall back to `mirror.bazel.build` and `bcr.cloudflaremirrors.com`, so a proxy that blocks GitHub archive URLs needs nothing extra.

2. Work in the main folder on the checked-out branch. You need no slot.

3. Try one test:

   ```sh
   dx test //cli/path:dx_path_test
   ```

Without a key, leave `--config=bb` and `--config=ci` off.

## Add a language

```sh
bazel run //tools/new_language -- <lang> [title]
```

It creates the `<lang>/` skeleton. Fill in `lang.json`; its `title` names the docs page. If the language doesn't run on a platform, give the reason under `unsupported` (`"unknown"` if nobody has found out). `lang_support("<lang>", <pinned cells>)` in `core/platform_support.bzl` then marks the targets incompatible there, and dx shows the reason.

## Bump a Bazel module

For every `bazel_dep` that consumers get, the oldest supported version equals the one rules_dx tests with. Tools parse the `# floor: equals tested` line above each, so leave it as written. Move both together and check:

```sh
dx update --apply bazel:<dep> <version>
bazel test //core/modules:consumer_deps_test
```

The test fails when a `single_version_override` or `e2e/MODULE.bazel` pins another version.

## Run the quality tests

These cover `dx check`, `lint`, `typecheck` and `format`:

```sh
bazel test //core/quality/...
bazel test //core/quality/testdata:real_results
bazel test //core/quality/testdata:tool_overrides
bazel test //core/quality/testdata:runner_matrix
```

## Show that no file lost a check

Before you change how `dx check` finds files, or move a rule to check targets, record which target checks which file, and again after. Compare on the same platform:

```sh
bazel run //tools/quality/check_coverage -- --record before.txt
bazel run //tools/quality/check_coverage -- --record after.txt
bazel run //tools/quality/check_coverage -- --lost before.txt after.txt
```

To limit it to some directories, list them after the file name, the same ones each time:

```sh
bazel run //tools/quality/check_coverage -- --record before.txt python/tests rust/tests
```

`--lost` fails when it prints `lost` (no non-`manual` target runs that tool on the file any more), `unchecked` (a file newly without a check), or `skipped` or `unbuilt` (a target with no result, so a loss could hide there). `owner` (a new target owns the check) and `still unbuilt` (fails the same way both times) don't fail; name the latter in your pull request.

To cover `skipped` and `unbuilt` targets, record on a platform that builds them and pass both pairs:

```sh
bazel run //tools/quality/check_coverage -- --lost linux-before.txt linux-after.txt windows-before.txt windows-after.txt
```

## File an issue

Use the bug template and paste the output of `dx status --all`.

Each issue except pinned guides gets one priority:

- `P0`: the agent dev loop (worktrees, slots, fix, check, CI, launcher, JSON).
- `P1`: bugs in existing features.
- `P2`: improving and finishing existing features.
- `P3`: new languages, platforms and features.

Other labels are `bug`, `enhancement`, `tracking`, `needs-host` (needs macOS, Windows, a GPU or signing secrets), `blocked`, `model:haiku`, `model:sonnet`, `model:opus` and `model:human` (which agent lane takes it), and `dogfood`, never the only one.

A `blocked` issue has a line starting with `Blocked on:`, naming `#N` issues, `owner/repo#N`, a pull request or issue URL, or the action the owner must take. The daily `audit` workflow removes the label once everything named is closed or merged. To wait for another repository's release, write `Blocked on: <PR URL> (merged and in a <module> release)`; unblock by hand if the fix ships as a backport or that repository has no GitHub releases.

Filters: [user issues](https://github.com/devhusdk/rules_dx/issues?q=is%3Aissue+is%3Aopen+-label%3Adogfood), [dogfood issues](https://github.com/devhusdk/rules_dx/issues?q=is%3Aissue+is%3Aopen+label%3Adogfood).

## The dx you run here

Put the [global shim](docs/cli/commands/README.md#global-shim) on your PATH as `dx`, not the full binary. Here the shim builds `//cli/cli:dx` from your checkout and runs it. `dx worktree` is the exception: it runs one shared dx built from the main checkout's committed `HEAD`. To try a change to `dx worktree`, run `bazel run //cli/cli:dx -- worktree ...`.
