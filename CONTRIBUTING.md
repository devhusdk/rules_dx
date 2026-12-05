# Contributing

This page helps you change rules_dx and get your change merged. rules_dx runs everything through Bazel, the build tool that builds and tests each part of the repo. `tools/dx` is the repo's own copy of `dx`.

Read [AGENTS.md](AGENTS.md) before you change code, and `docs/design/layout.md` before you add or move a language.

## Make a change

1. Make a branch in your clone:

   ```sh
   git switch -c <branch>
   ```

2. Edit the code. Update tests and user docs when behaviour changes. Never edit a generated file by hand; run its generator.

3. Let the formatters and linters fix what they can:

   ```sh
   tools/dx check --apply --affected
   ```

   `--affected` limits the run to the Bazel targets your change reaches. A target is one buildable thing, like a library or a test, named by a label such as `//cli/cli:dx`.

4. Run the tests your change reaches:

   ```sh
   tools/dx test --affected
   ```

5. Check that generated files are up to date:

   ```sh
   bazel run //dx:generate_check
   ```

6. Run the gate before you open the pull request:

   ```sh
   tools/dx check --affected
   ```

7. Push and open the pull request.

Warnings count as errors. Library crates return typed errors; only binaries turn them into exit codes.

To run everything, use `tools/dx test //...`. `//...` means every target in the repo, so this takes a long time.

### Work in a slot

A slot is a second checkout with its own branch and Bazel server. Use one to keep a change, or an agent, apart from your clone:

```sh
tools/dx worktree add <branch>
```

Run the same steps in the path it prints. Free the slot once the pull request is open:

```sh
tools/dx worktree release
```

## What CI runs

A pull request runs `check (<host>)` on every platform. Each runs `tools/dx check --affected` against the pull request base, so it checks and tests only the targets your change reaches. A docs-only change runs only the docs checks. When your change reaches a file rules_dx ships or `e2e/`, `e2e (<host>)` runs the `e2e` workspace on every platform; otherwise it passes at once. The merge queue and push to `main` run the same jobs.

The full `tools/dx check`, every test and the `e2e` consumer run every night on every platform. A failed nightly opens the issue `nightly CI failed`. To start that run on a branch, dispatch `ci.yml`:

```sh
gh workflow run ci.yml --ref <branch>
```

## Run tests on another platform

You can run a test on macOS or Windows in CI with `evidence.yml`. If you cannot dispatch workflows, comment on the issue or pull request:

```text
/evidence platforms=["macos_arm64"] task=test scope=//pkg/...
```

It dispatches the run and replies with its URL. Each run posts the commit status `evidence/<platform>/<task>/<scope>` on the commit: pending at dispatch, then success, failure or error. Watch it with:

```sh
gh pr checks <n> --watch
```

A second run for the same platform, task and scope on one commit replaces the status.

## Refresh the lock

A change to a `MODULE.bazel`, a `.bzl` file, `patches/**`, `.bazelversion`, a `pins.json` or `zig/private/sdk_versions.json` refreshes `MODULE.bazel.lock` in the same pull request. `dx check --apply`, `dx update --apply` and the version bump do it for you:

```bash
tools/dx check --apply --affected
```

Commit the lock. Check that it matches a from-scratch record without writing:

```bash
tools/dx run //tools/testing:locks -- --check
```

`tools/dx` registers a git merge driver for the lock. When two branches edit different entries of `MODULE.bazel.lock`, the merge combines them. When both edit the same entry, the merge drops that entry, exits 0 and prints a hint; run `tools/dx check --apply` to regenerate it and commit the result. A `lockFileVersion` that differs between the three sides stops the merge with the same hint. Without a built `dx`, the driver takes the incoming lock whole and prints the same hint.

## Use the remote cache

A remote cache lets Bazel reuse results that other machines already built. Export your BuildBuddy API key, and `tools/dx` reads the remote cache from then on:

```sh
export BUILDBUDDY_API_KEY=<key>
tools/dx test --affected
```

Outside CI, when `BUILDBUDDY_API_KEY` or `REMOTE_CACHE_HEADER` is set, `tools/dx` and `tools\dx.cmd` write `common --config=bb-ro` to `.dx/local/remote_cache.bazelrc`, which `.bazelrc` imports. The file holds no key. Without a key they delete it, so builds run without the remote cache. `--config=bb-ro` reads the cache without writing to it, and builds an action on this machine when the cache fails or does not answer.

To write to the cache too, add `--config=bb`:

```sh
tools/dx test --affected -- --config=bb
```

`--config=bb` reads the key from the environment through `tools/buildbuddy-credential-helper.sh` on Linux and macOS. Never put the key in `user.bazelrc` or any other rc file, and never pass `--announce_rc`.

A cache hit needs the same action key as CI. `--remote_default_exec_properties`, which `--config=rbe` sets, is part of every action key, even for actions that run on this machine. Keep `--config=rbe` out of your `~/.bazelrc` defaults, or no action hits the cache.

## Work in a cloud container

Use these steps when you or an agent start from a fresh Linux checkout, such as a cloud agent container.

1. Build dx once. If the environment has a setup script, put this line in it:

   ```sh
   tools/dx --version
   ```

   With a read-only key in `BUILDBUDDY_API_KEY` and `remote.buildbuddy.io` reachable, the first build and every later one read the remote cache, as [Use the remote cache](#use-the-remote-cache) says. To see the `remote cache hit` count of the launcher's build of dx:

   ```sh
   export DX_LAUNCHER_BAZEL_FLAGS='--ui_event_filters=+info'
   ```

   Outside CI, the launcher runs the actions of its dx build on this machine, even when an rc file sets `--remote_executor`. It still reads the remote cache.

   When `bazel` is not on `PATH`, `tools/dx` downloads the Bazelisk pinned in `tools/bazelisk/pin.env` from GitHub, checks its sha256 and keeps it in `~/.cache/dx/bazelisk`. That Bazelisk fetches Bazel from GitHub releases too, unless you set `BAZELISK_BASE_URL`. Without the remote cache, on 4 CPUs and 8 GB of memory, the first `tools/dx --version` takes about 9 minutes, including the Bazelisk and Bazel downloads. It uses up to 4.5 GB of memory and about 7 GB of disk.

   With the read-only remote cache, on 4 CPUs and 15 GB of memory, the first `tools/dx --version` takes about 3 minutes.

   A release checkout skips that build. When `cli/prebuilt/pins.bzl` pins a release and the checkout is that release, a git checkout at tag `v<DX_VERSION>` with no edits to tracked files or a release archive, `tools/dx` on Linux and `tools\dx.cmd` on Windows download the released `dx` from GitHub releases, check its sha256 and keep it in `~/.cache/dx/prebuilt`, or in `%LOCALAPPDATA%\dx\prebuilt` on Windows when `HOME` is not set. Any other checkout builds `dx` from source. If the download fails, the launcher builds from source too.

   The first run needs these hosts: `github.com` and `release-assets.githubusercontent.com` for the Bazelisk and Bazel downloads, and `bcr.bazel.build`, the Bazel module registry. If the network blocks one, `tools/dx` stops with a line that names the host; allow it in the container's network settings.

   GitHub source archives also come from `mirror.bazel.build` and `bcr.cloudflaremirrors.com`. `tools/workspace/downloader.cfg` tries those first, so a proxy that blocks `github.com/<owner>/<repo>/archive/` or `codeload.github.com` needs no other step.

2. Work in a slot, as `AGENTS.md` says. A slot is a second checkout with its own Bazel server and output base. Stop the main checkout's Bazel server first, so only one server holds memory:

   ```sh
   ~/.cache/dx/bazelisk/*/bazel shutdown
   cd "$(tools/dx worktree add <branch> --create=origin/main --path-only)"
   tools/dx --version
   ```

   The slot gets a copy of your `user.bazelrc`. The copy leaves out `startup` lines that set `--output_base`.

3. Run one test:

   ```sh
   tools/dx test //cli/path:dx_path_test
   ```

   After step 1, on 4 CPUs and 8 GB of memory, this takes about 11 seconds.

Until dx is built, the hooks in `.claude/settings.json` let commands run without building it. They still stop `dx deploy --apply`.

Without user namespaces, Bazel uses `processwrapper-sandbox` instead of `linux-sandbox` on its own. You need no flag.

Without a key, the remote cache returns no hits, so leave `--config=bb` and `--config=ci` off. With a key, `tools/dx` already turns on `--config=bb-ro`.

## Add a language

```sh
bazel run //tools/new_language -- <lang> [title]
```

It creates `<lang>/` with `defs.bzl`, `extensions.bzl`, `BUILD.bazel`, `lang.json`, `pins.json`, `private/` and `tests/`. Fill in `lang.json` and add the language to `tools/docs/languages/pages.bzl`. Then refresh the unsupported-platform list:

```sh
bazel run //tools/docs/support_matrix:update
```

## Bump a Bazel module

A Bazel module is a dependency declared with `bazel_dep` in `MODULE.bazel`. For every module that consumers get, the oldest supported version (the floor) equals the version rules_dx tests with. Each one has a `<DEP>_VERSION` in `core/modules/versions.bzl`, and a `# floor: equals tested` line sits right above its `bazel_dep`. Tools parse that line, so keep it as written.

To bump one, run this. It moves the floor and the tested version together:

```sh
tools/dx update --apply bazel:<dep> <version>
```

Then run the check:

```sh
bazel test //core/modules:consumer_deps_test
```

It fails when a floor and its tested version differ, or when a consumer `module_fragment.bazel` file pins a module above its floor.

## Run the quality tests

These cover the `dx check`, `dx lint`, `dx typecheck` and `dx format` machinery in `core/quality/`:

```sh
bazel test //core/quality/testdata:real_results
bazel test //core/quality/testdata:tool_overrides
bazel test //core/quality/testdata:runner_matrix
bazel test //core/quality/testdata:aspects
bazel test //core/quality/testdata:structure
bazel test //core/quality:consumer_policy
bazel test //core/quality:rust_policy
bazel test //core/quality:scripts
bazel test //core/quality:starlark_units
```

## File an issue

Use the bug template and paste the output of `dx status`.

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

## The local dx copy

`.dx/local/launcher` holds a copy (about 50 MB) of the last dx you built. `tools/dx worktree add`, `release` and `hook` run that copy without rebuilding, so they never wait on Bazel. Any other `tools/dx` command, or `bazel build //dx/launch:dx`, rebuilds dx first when its source changed. Both launchers run dx from the copy, so a running dx never locks `bazel-bin`; `dx.exe.old.*` files may stay while an old dx is still running.

You can delete the copy any time; `tools/dx` recreates it. `tools/dx worktree prune --apply --bases` drops it in free slots.
