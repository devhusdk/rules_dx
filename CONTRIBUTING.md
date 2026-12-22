# Contributing

This page helps you change rules_dx and get your change merged. rules_dx runs everything through Bazel, the build tool that builds and tests each part of the repo. `dx` is the repo's own copy of `dx`.

Read [AGENTS.md](AGENTS.md) before you change code, and `docs/design/layout.md` before you add or move a language.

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
dx worktree add <branch>
```

Run the same steps in the path it prints. Free the slot once the pull request is open:

```sh
dx worktree release
```

## What CI runs

A pull request runs one `check (<host>)` job per platform. Windows also has `check (<host>, symlinks off)`, which runs without symlinks. Each job runs `dx check --output=json //...`, and `check (linux_x86_64)` adds `--coverage`. The `e2e` consumer checks are tests in `//tools/ci`. No test is left out by its tags. The merge queue and a push to `main` run the same jobs. A newer push cancels the run of an older one. The docs publish also runs on a push to `main`.

The full `dx check` and every test, the `e2e` consumer tests included, run every night on every platform through `nightly.yml`. A failed nightly opens the issue `nightly CI failed`. To start that run on a branch, dispatch `ci.yml`:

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

`dx` registers a git merge driver for the lock. When two branches edit different entries of `MODULE.bazel.lock`, the merge combines them. When both edit the same entry, the merge drops that entry, exits 0 and prints a hint; run `dx check --apply` to regenerate it and commit the result. A `lockFileVersion` that differs between the three sides stops the merge with the same hint. Without a built `dx`, the driver takes the incoming lock whole and prints the same hint.

## Use the remote cache

`dx.toml` names the BuildBuddy cache. Store your BuildBuddy API key once per machine. Every checkout and worktree slot then uses the cache. dx also finds a key in `BUILDBUDDY_API_KEY` or `~/.config/buildbuddy/key`. Otherwise paste the key at the prompt:

```sh
(umask 077; mkdir -p ~/.config/dx/remote-cache; read -rs key; printf '%s\n' "$key" > ~/.config/dx/remote-cache/remote.buildbuddy.io)
dx status
```

The `remote_cache` line of `dx status` shows where the key came from and the remote cache hits of the last build. See `docs/remote-cache.md`.

Never put the key in `user.bazelrc` or any other rc file, and never pass `--announce_rc`.

## Work in a cloud container

Use these steps when you or an agent start from a fresh Linux checkout, such as a cloud agent container.

1. Install Bazelisk as `bazel` and the global `dx` (or build dx once with `bazel run //cli/cli:dx -- --version`). In this repo `dx` always builds from source and never uses a prebuilt. If the environment has a setup script, put this line in it:

   ```sh
   dx --version
   ```

   With a read-only key in `BUILDBUDDY_API_KEY` and `remote.buildbuddy.io` reachable, the first build and every later one read the remote cache, as [Use the remote cache](#use-the-remote-cache) says. Without the remote cache, on 4 CPUs and 8 GB of memory, the first build takes about 9 minutes. It uses up to 4.5 GB of memory and about 7 GB of disk.

   With the read-only remote cache, on 4 CPUs and 15 GB of memory, the first build takes about 3 minutes.

   The first run needs these hosts: `github.com` and `release-assets.githubusercontent.com` for the Bazel downloads, and `bcr.bazel.build`, the Bazel module registry. If the network blocks one, `dx` stops with a line that names the host; allow it in the container's network settings.

   GitHub source archives also come from `mirror.bazel.build` and `bcr.cloudflaremirrors.com`. `tools/workspace/downloader.cfg` tries GitHub first and the mirrors after it, so a proxy that blocks `github.com/<owner>/<repo>/archive/` or `codeload.github.com` needs no other step.

2. Work in a slot, as `AGENTS.md` says. A slot is a second checkout with its own Bazel server and output base. Stop the main checkout's Bazel server first, so only one server holds memory:

   ```sh
   ~/.cache/dx/bazelisk/*/bazel shutdown
   cd "$(dx worktree add <branch> --create=origin/main --path-only)"
   dx --version
   ```

   The slot gets a copy of your `user.bazelrc`. The copy leaves out `startup` lines that set `--output_base`.

3. Run one test:

   ```sh
   dx test //cli/path:dx_path_test
   ```

   After step 1, on 4 CPUs and 8 GB of memory, this takes about 11 seconds.

Until dx is built, the hooks in `.claude/settings.json` let commands run without building it. They still stop `dx deploy --apply`.

Without user namespaces, Bazel uses `processwrapper-sandbox` instead of `linux-sandbox` on its own. You need no flag.

Without a key, leave `--config=bb` and `--config=ci` off. With a key, `dx` already uses the remote cache.

## Add a language

```sh
bazel run //tools/new_language -- <lang> [title]
```

It creates `<lang>/` with `defs.bzl`, `extensions.bzl`, `BUILD.bazel`, `lang.json`, `pins.json`, `private/` and `tests/`. Fill in `lang.json` and add the language to `tools/docs/languages/pages.bzl`. If `lang.json` lists `unsupported` platforms, add `lang_unsupported(name = "<lang>_unsupported")` to `core/platforms/BUILD.bazel` and the language to `UNSUPPORTED_CONSTRAINTS` in `core/platforms/unsupported.bzl`. The build generates the list dx reads.

## Bump a Bazel module

A Bazel module is a dependency declared with `bazel_dep` in `MODULE.bazel`. For every module that consumers get, the oldest supported version (the floor) equals the version rules_dx tests with. Each one has a `<DEP>_VERSION` in `core/modules/versions.bzl`, and a `# floor: equals tested` line sits right above its `bazel_dep`. Tools parse that line, so keep it as written.

To bump one, run this. It moves the floor and the tested version together:

```sh
dx update --apply bazel:<dep> <version>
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
bazel test //core/quality/tests/all_languages:consumer_policy
bazel test //core/quality:rust_policy
bazel test //core/quality:scripts
bazel test //core/quality/tests:starlark_units //core/quality/tests/all_languages:starlark_units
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

## The dx you run here

Put the [global shim](docs/cli/commands/README.md#global-shim) on your PATH as `dx`, never the full dx binary. In this repository the shim builds `//cli/cli:dx` and runs `bazel-bin/cli/cli/dx`, so each `dx` command runs dx built from the current checkout. It skips Bazel when the checkout, rc files, environment and built binary have not changed since the last build. `dx worktree ...` is different: in every checkout it runs one shared dx, built from the main checkout's committed `HEAD` in a copy under the dx cache. To try a change to `dx worktree` itself, run `bazel run //cli/cli:dx -- worktree ...` in your slot.
