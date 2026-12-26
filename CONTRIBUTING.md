# Contributing

This page helps you change rules_dx and get your change merged. You run everything with `dx`, which calls Bazel, the tool that builds and tests each part of the repo. In this repo `dx` runs from your checkout's own source; see [The dx you run here](#the-dx-you-run-here).

Read [AGENTS.md](AGENTS.md) before you change code, and the [layout rules](docs/design/layout.md) before you add or move a language.

## Make a change

1. Make a branch in your clone:

   ```sh
   git switch -c <branch>
   ```

2. Edit the code. Update tests and user docs when behaviour changes. Never edit a generated file by hand; run its generator.

3. Let the formatters and linters fix what they can:

   ```sh
   dx check --apply <paths>
   ```

   Pass the files, directories or labels you changed. A label names one buildable thing, like a library or a test, such as `//cli/cli:dx`.

4. Run the tests for what you changed:

   ```sh
   dx test <paths>
   ```

5. Check that generated files are up to date:

   ```sh
   bazel run //dx:generate_check
   ```

6. Check what you changed before you open the pull request. CI runs the full gate:

   ```sh
   dx check <paths>
   ```

7. Push and open the pull request.

Warnings count as errors. Library crates return typed errors; only binaries turn them into exit codes.

To run everything, use `dx test //...`. `//...` means every target in the repo, so this takes a long time.

### Work in a slot

A slot is a second checkout with its own branch and Bazel server. Use one to keep a change, or an agent, apart from your clone:

```sh
cd "$(dx worktree add <branch> --path-only)"
```

Then follow the same steps. Free the slot once the pull request is open:

```sh
dx worktree release
```

## What CI runs

A push to `main` runs one `check (<host>)` job per platform. Windows also has `check (<host>, symlinks off)`, which runs without symlinks. Each job runs `dx check --output=json //...`, and `check (linux_x86_64)` adds `--coverage`, which runs the tests once, under coverage. `coverage (linux_x86_64)` then compares the coverage of that run with `coverage_min` in `MODULE.bazel`, so too little coverage fails that job and not the check. The `e2e` consumer checks are tests in `//tools/ci`. No test is left out by its tags. A newer push never stops a run: it waits for the run to end, and replaces an older push that still waits. A pull request starts no check. The docs publish also runs on a push to `main`.

To run the same jobs on a branch, dispatch `ci.yml`:

```sh
gh workflow run ci.yml --ref <branch>
```

## Run tests on another platform

You can run a test on macOS or Windows in CI with `evidence.yml`. If you cannot dispatch workflows, submit a review on the pull request. Its first line is the command:

```text
/evidence platforms=["macos_arm64"] task=test scope=//pkg/...
```

It dispatches the run and replies with its URL. The pull request must come from a branch of this repository and have no merge conflict. Each run posts the commit status `evidence/<platform>/<task>/<scope>` on the commit: pending at dispatch, then success, failure or error. Watch it with:

```sh
gh pr checks <n> --watch
```

A second run for the same platform, task and scope on one commit replaces the status.

To run Windows hosts without symlinks, add `windows_symlinks=off`:

```text
/evidence platforms=["windows_x86_64","windows_arm64"] task=test scope=//pkg/... windows_symlinks=off
```

Every Bazel server in the run then starts with `--nowindows_enable_symlinks` and cannot create a symlink. The status is `evidence/<platform>/<task>/<scope>/windows-symlinks-off`.

## Refresh the lock

A change to a `MODULE.bazel`, a `.bzl` file, `patches/**`, `.bazelversion` or a `pins.json` refreshes `MODULE.bazel.lock` in the same pull request. `dx check --apply`, `dx update --apply` and the version bump do it for you:

```bash
dx check --apply
```

Commit the lock. Check that it matches a from-scratch record without writing:

```bash
dx run //tools/testing:locks -- --check
```

When a merge or rebase stops on `MODULE.bazel.lock`, solve the other conflicts first. Then take either side of the lock and write it again:

```bash
git checkout --theirs MODULE.bazel.lock
dx check --apply
git add MODULE.bazel.lock
```

## Use the remote cache

`.bazelrc` names the BuildBuddy cache. Store your BuildBuddy API key once per machine. Every checkout and worktree slot then uses the cache. dx also finds a key in `BUILDBUDDY_API_KEY` or `~/.config/buildbuddy/key`. Otherwise paste the key at the prompt:

```sh
(umask 077; mkdir -p ~/.config/dx/remote-cache; read -rs key; printf '%s\n' "$key" > ~/.config/dx/remote-cache/remote.buildbuddy.io)
dx status --all
```

The `remote_cache` line of `dx status --all` shows where the key came from and the remote cache hits of the last build. See [Remote cache](docs/remote-cache.md).

Never put the key in `user.bazelrc` or any other rc file, and never pass `--announce_rc`.

## Work in a cloud container

Use these steps when you or an agent start from a fresh Linux checkout, such as a cloud agent container.

1. Install Bazelisk as `bazel` and the global `dx` (or build dx once with `bazel run //cli/cli:dx -- --version`). In this repo `dx` always builds from source and never uses a prebuilt. If the environment has a setup script, put this line in it:

   ```sh
   dx --version
   ```

   With a read-only key in `BUILDBUDDY_API_KEY`, `DX_REMOTE_CACHE_READ_ONLY=1` in the environment and `remote.buildbuddy.io` reachable, the first build and every later one read the remote cache, as [Use the remote cache](#use-the-remote-cache) says. Without the remote cache, on 4 CPUs and 8 GB of memory, the first build takes about 9 minutes. It uses up to 4.5 GB of memory and about 7 GB of disk.

   With the read-only remote cache, on 4 CPUs and 15 GB of memory, the first build takes about 70 seconds.

   The first run needs these hosts: `github.com` and `release-assets.githubusercontent.com` for the Bazel downloads, and `bcr.bazel.build`, the Bazel module registry. If the network blocks one, `dx` stops with a line that names the host; allow it in the container's network settings.

   GitHub source archives also come from `mirror.bazel.build` and `bcr.cloudflaremirrors.com`. `tools/workspace/downloader.cfg` tries GitHub first and the mirrors after it, so a proxy that blocks `github.com/<owner>/<repo>/archive/` or `codeload.github.com` needs no other step.

2. Work in a slot, as `AGENTS.md` says. A slot is a second checkout with its own Bazel server and output base. Stop the main checkout's Bazel server first, so only one server holds memory:

   ```sh
   ~/.cache/dx/bazelisk/*/bazel shutdown
   cd "$(dx worktree add <branch> --create=origin/main --path-only)"
   ```

   The slot gets a copy of your `user.bazelrc`. The copy leaves out `startup` lines that set `--output_base`.

3. Run one test:

   ```sh
   dx test //cli/path:dx_path_test
   ```

   After step 1, on 4 CPUs and 8 GB of memory, this takes about 11 seconds.

Without user namespaces, Bazel uses `processwrapper-sandbox` instead of `linux-sandbox` on its own. You need no flag.

Without a key, leave `--config=bb` and `--config=ci` off. With a key, `dx` already uses the remote cache.

## Add a language

```sh
bazel run //tools/new_language -- <lang> [title]
```

It creates `<lang>/` with `defs.bzl`, `extensions.bzl`, `BUILD.bazel`, `lang.json`, `pins.json`, `private/` and `tests/`. Fill in `lang.json`; its `title` also names the docs page. If it does not run on a platform, give the reason under `unsupported` in `lang.json`, or `"unknown"` when nobody has found it yet. `lang_support("<lang>", <pinned cells>)` in `core/platform_support.bzl` makes the targets incompatible there, and dx shows the reason. The other helpers in that file and in `core/cells.bzl` take `"<lang>"` for the same purpose.

## Bump a Bazel module

A Bazel module is a dependency declared with `bazel_dep` in `MODULE.bazel`. For every module that consumers get, the oldest supported version (the floor) equals the version rules_dx tests with. A `# floor: equals tested` line sits right above its `bazel_dep`. Tools parse that line, so keep it as written.

To bump one, run this. It moves the floor and the tested version together:

```sh
dx update --apply bazel:<dep> <version>
```

Then run the check:

```sh
bazel test //core/modules:consumer_deps_test
```

It fails when a `single_version_override` differs from its `bazel_dep` version, or when `e2e/MODULE.bazel` pins another version than `MODULE.bazel`.

## Run the quality tests

These cover the `dx check`, `dx lint`, `dx typecheck` and `dx format` machinery:

```sh
bazel test //core/quality/...
```

These suites each run one part of them:

```sh
bazel test //core/quality/testdata:real_results
bazel test //core/quality/testdata:tool_overrides
bazel test //core/quality/testdata:runner_matrix
```

## Show that no file lost a check

Before you change how `dx check` finds files, or move a rule to check targets, record which target checks which file. Record again after the change, on the same platform, and compare:

```sh
bazel run //tools/quality/check_coverage -- --record before.txt
bazel run //tools/quality/check_coverage -- --record after.txt
bazel run //tools/quality/check_coverage -- --lost before.txt after.txt
```

To check only some directories, name them after the list. Use the same directories for every list you compare:

```sh
bazel run //tools/quality/check_coverage -- --record before.txt python/tests rust/tests
```

`--record` builds the checks of these directories, and those of every target tagged `manual`. The lines of a list start with:

- `scope`: the platform and the directories of this list. No directories means the whole repo.
- `checked`: a file, a tool, the kind of check, and the target that owns the check.
- `manual`: the same, for a target tagged `manual`.
- `skipped`: a target, or a tool on a target, that does not run on this platform.
- `unbuilt`: a `manual` target whose checks fail to build, and the cause: the action that failed or the analysis error, and the target it belongs to.
- `unchecked`: a file that dx has a tool family for but that no target checks.

`--lost` starts each line with the list it is about. It refuses lists whose `scope` lines do not match. It fails when it prints one of these:

- `lost`: no target runs this tool on this file any more, only `manual` targets do, or a target lost the check and no new target got it.
- `unchecked`: a file that has no check now, and was not `unchecked` before.
- `skipped` or `unbuilt`: a target in either list that has no result, so a check could be lost there without a trace.

These lines do not fail:

- `owner`: the file still has the check, but a new target owns it.
- `still unbuilt`: a target that fails to build for the same cause in both lists, as some fixtures do on purpose. Name these in the pull request.

To cover the `skipped` and `unbuilt` targets, record both lists on another platform that builds them, and add that pair:

```sh
bazel run //tools/quality/check_coverage -- --lost linux-before.txt linux-after.txt windows-before.txt windows-after.txt
```

## File an issue

Use the bug template and paste the output of `dx status --all`.

Each issue except pinned guides gets one priority label:

- `P0`: agent dev loop (worktrees, slots, fix, check, CI, launcher, JSON).
- `P1`: bugs in existing features.
- `P2`: improve and finish existing features.
- `P3`: new languages, platforms and features, last.

Other labels:

- `bug`, `enhancement`, `tracking`.
- `needs-host`: needs macOS, Windows, a GPU, or signing secrets.
- `blocked`: waiting on something only the owner can do.
- `model:haiku`, `model:sonnet`, `model:opus` and `model:human` pick which agent lane handles the issue.
- `dogfood`: an extra label, never the only one.

A `blocked` issue has a body line that starts with `Blocked on:`, followed by what it waits for: `#N` issues, `owner/repo#N` issues or pull requests in other repositories, a pull request or issue URL, or the owner action. A bare `#N` always means this repository, so write other repositories in full. The daily `audit` workflow removes the label once every named issue is closed or pull request merged, and comments once on a `blocked` issue without the line. To wait for a release of another repository, name the pull request, not an issue, and write `Blocked on: <PR URL> (merged and in a <module> release)`: the label then stays until the repository's latest GitHub release contains the merge commit. Unblock by hand when the fix ships as a cherry-picked backport or the repository has no latest GitHub release.

Filters: [user issues](https://github.com/devhusdk/rules_dx/issues?q=is%3Aissue+is%3Aopen+-label%3Adogfood), [dogfood issues](https://github.com/devhusdk/rules_dx/issues?q=is%3Aissue+is%3Aopen+label%3Adogfood).

## The dx you run here

Put the [global shim](docs/cli/commands/README.md#global-shim) on your PATH as `dx`, never the full dx binary. In this repository the shim builds `//cli/cli:dx` and runs `bazel-bin/cli/cli/dx`, so each `dx` command runs dx built from the current checkout. It skips Bazel when the checkout, rc files, environment and built binary have not changed since the last build. `dx worktree ...` is different: in every checkout it runs one shared dx, built from the main checkout's committed `HEAD` in a copy under the dx cache. To try a change to `dx worktree` itself, run `bazel run //cli/cli:dx -- worktree ...` in your slot.
