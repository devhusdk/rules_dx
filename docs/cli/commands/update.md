# `dx update`

Use `dx update` to check that your lock files are current, move your dependencies to newer versions, and open pull requests for the updates.

```sh
dx update             # check, write nothing
dx update --outdated  # list newer versions
dx update --apply     # write the updates
```

Review what `--apply` wrote with `git diff`, then run `dx check`. This is the only check that your lock files are current: `bazel build` and `dx check` don't look. With no selector it also covers [`MODULE.bazel.lock`](#modulebazellock).

dx works on [dependency sets](dependency-sets.md), each a lock file plus the manifests it locks. To move only some of them, name a set or a package:

```sh
dx update --apply go
dx update --apply --prune crates
dx update --apply crates:anyhow 1.0.100
dx update --pr crates
```

`dx generate --apply` also writes `<set>.update`, `<set>.license` and `<set>.security` targets, so `bazel run //:crates.update -- --apply` updates one set.

## MODULE.bazel.lock

`dx update` with no selector checks the lock with `bazel mod deps --lockfile_mode=error` and writes nothing. `dx update --apply` runs `--lockfile_mode=update`. With selectors, `--apply` refreshes the lock only when it updated a set, and a check skips it. `--offline` skips it too.

With no lock file, dx prints `not checked:` or `not updated:` with the command that creates it, and an `update_unchecked` notice in JSON. The exit code doesn't change.

A stale lock, including `MODULE.bazel` errors Bazel reports the same way, fails with `lock_stale` and exit `1`. JSON otherwise reports `update_set_current` or `update_set_success`, `lock_failed` when Bazel can't check, or `update_failed` when it can't refresh.

### Registries

The lock records the registry of each module, so only registries the repository sets may write it: those in its root `.bazelrc` or an rc file it imports and commits (not `user.bazelrc` or git-ignored imports; if an outer repository ignores the whole workspace, only the workspace's own ignore rules count). With a registry from `~/.bazelrc`, the system `bazel.bazelrc`, the `BAZELRC` file, `user.bazelrc` or the command line, these commands stop, leave the lock alone and name the file and line:

- `dx update --apply`, also through `--pr` (updated sets keep their changes)
- `dx generate --apply`, and the generate step of `check --apply` and `init --apply`
- `dx init --apply` before it refreshes the lock for a new `.bazelversion` (it restores `.bazelversion`)
- `dx upgrade --apply`, before it writes

No other command checks, so `dx build`, `dx test` or `bazel build` can still write such a registry into the lock unless `--lockfile_mode` is `error` or `off`.

To fix it, add this to your repository's `.bazelrc`:

```text
common --registry=https://bcr.bazel.build
```

Bazel asks registries in order, so one in `~/.bazelrc` comes after yours. One in the system file, or in a `user.bazelrc` imported above your line, comes first: remove it, or list yours before it. Only `dx init --apply` adds the line for you, together with the preset import, when no `--registry` is set.

## Usage

```text
dx update [--apply [--prune]] [--offline] [selector ...]
dx update --outdated [--fail-on info|warning|error] [selector ...]
dx update --pr [--automerge=none|patch|minor|all] [--min-age=<days>] [--allow-major] [--max-prs=<n>] [--export=<dir>] [selector ...]
dx update [--apply] [--offline] <set:package> <version>
dx update --apply <set:package>
```

## Flags

| Flag                                                         | What it does                                                                                                  |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| `--apply`                                                    | Writes the updates.                                                                                           |
| `--prune`                                                    | Needs `--apply`. Removes unused dependencies from the manifests.                                              |
| `--outdated`                                                 | Lists packages whose newest stable version is outside the declared range.                                     |
| `--pr`                                                       | Opens or refreshes one pull request per set.                                                                  |
| `--automerge=none\|patch\|minor\|all`                        | Auto-merge level. Default `patch`. Needs `--pr`.                                                              |
| `--min-age=<days>`                                           | Skips versions younger than this. Default `7`, `0` turns it off. Needs `--pr`.                                |
| `--allow-major`                                              | Includes major updates. Needs `--pr`.                                                                         |
| `--max-prs=<n>`                                              | Opens no new pull request once `n` `dx-update/` pull requests are open. Default `5`. Needs `--pr`.            |
| `--export=<dir>`                                             | Writes updates to a folder instead of GitHub. Needs `--pr`. See [Export](#export).                            |
| `--offline`                                                  | No network. A set that can't run offline fails with `offline_required`.                                       |
| `--fail-on info\|warning\|error`                             | Needs `--outdated`. Unused and missing dependencies are warnings, so the default `warning` exits `1` on them. |
| `--bazel-startup-option <token>`                             | Passes `--output_base=<path>` or `--output_user_root=<path>` to every Bazel run. Repeatable.                  |
| `-o`, `--output text\|json`                                  | Output format. Default `text`, or `json` when a coding agent runs dx.                                         |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color` | [Global flags](README.md#global-flags).                                                                       |

`--report` and options after `--` exit `2`.

## Selectors

Pick what to update with any of these:

- A set name (`crates`) or one package (`web:vue`).
- A lock file or manifest (`apps/rs/Cargo.lock`), a target, a file or a folder. dx picks the sets they use.
- `//...` for every set.
- The built-ins `bazel`, `containers`, `github-actions` and `pins`.

```sh
dx update //apps/web:server     # check the sets this target uses
dx update --apply apps/web      # update the sets this folder uses
dx update --outdated apps/web   # list newer versions there
```

With no selector, dx takes every set `MODULE.bazel` declares. With none, `dx update` exits `2` (`--outdated` and `--pr` still check the built-ins). An unknown selector exits `2` and lists the set names.

Sets are always updated whole, so targets outside your folder can move too. When part of your selection uses no set, dx prints `not checked:` with the reason. Toolchains and `# dx:exclude` folders work as in [`dx security`](audit.md#scopes).

## Check and apply

`--apply` runs the pinned tool of each set, such as cargo, pnpm or uv. [Dependency Sets](dependency-sets.md) says what runs.

A few sets behave differently:

- `apt` sets move with the snapshot in `MODULE.bazel`, so there is nothing to update.
- dx doesn't write a `deno.lock`, so a `deno` set reports as pinned and `set:package` is unsupported. See [deno](dependency-sets.md#deno).
- Built-ins aren't dependency sets. A check or `--apply` of one exits `2`; use `--outdated`, `--pr` or a version.
- A check covers a whole lock file, so most sets report `unsupported` for `set:package` without `--apply`.
- `ansible`, `bicep`, `dub`, `fpm`, `luarocks`, `nuget`, `terraform` and `zig` run their own resolver, which needs the network. Under `--apply`, `set:package` is refused except for `dub` and `fpm`. `fpm` also moves untagged git dependencies to the newest commit.
- An unsupported set fails the run. Refresh it with `dx update --apply <set>`.
- `--offline` checks work only for `cargo`, `npm`, `uv`, Flutter `pub` and `maven` sets locked by rules_jvm_external (`composer` ignores the flag). `--apply --offline` fails.

An `npm` update can leave a peer dependency at an old version that no longer fits. If pnpm installs peers for you, dx resolves them again. A peer that still doesn't fit fails the set; add it to `package.json` at a version in the range dx prints.

dx leaves your tree clean when something goes wrong. A check that changes a file restores it and fails with `check_wrote`. A set that fails under `--apply` is restored while the others keep their updates, and the failure line ends with `(restored)`. If you stop dx mid-update, nothing is restored, so look at `git diff`.

### Prune

`--prune` deletes the declarations `--outdated` lists as `unused:`, then refreshes the locks. Run `dx generate --apply` first: with pending changes, the run fails and changes nothing. dx removes only entries that have their own line. The others print `update_unpruned` and you remove them by hand. Each removal prints:

```text
dx: update_pruned: <set>: <name> (removed from <manifest>:<line>): no target used it; if needed, declare it again and add <label> to deps or data
```

## Output

Text prints `dx: <code>: <message>` per failure, then counts of updated, current, pinned, unsupported and failed sets (`--quiet` hides them). A failed run also prints the command to rerun and, when useful, a `git checkout -- <paths>` to discard other updates.

With `-o json` you get `command_started`, one event per set and `command_finished`. Set events are `update_set_success`, `update_set_current` or `update_set_pinned` notices, or errors such as `update_failed`, `update_set_unsupported`, `check_wrote`, `offline_required` or `backend_unavailable`. You may also see `update_unchecked` and `update_recovery` notices.

## Exit codes

| Code | Meaning                                                                                                                                                                                           |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                                                                                                          |
| `1`  | A set is unsupported or failed, a stale `MODULE.bazel.lock`, a pending change without `--apply`, a failed lookup, an unused or missing dependency at `--fail-on`, or another operational failure. |
| `2`  | Usage or scope error, an unknown set, or `invalid_config` for dependency sets dx can't load.                                                                                                      |
| `36` | A read or write failure, a tool or `git` that can't start, or a registry dx can't reach.                                                                                                          |

A manifest dx can't parse, a dirty working tree (for `--pr`) and a refused GitHub request exit `1`.

## Outdated

```sh
dx update --outdated
dx update --outdated crates
dx update --outdated github-actions bazel:.bazelversion
```

`--outdated` reads registries and writes nothing. It skips yanked versions, prereleases, dist-tags such as `latest` or `next`, and path, git, workspace and renamed entries, and never lists a version older than your requirement allows. It also skips npm `catalog:`, `npm:`, `file:`, `link:` and `portal:` specs, PyPI requirements with no version, Go indirect or replaced modules, and dub branch pins. A failed publish-date request counts as a failed lookup. Each line shows the command to apply it:

```text
<set>:<package> <current> -> <latest> (published <time>): <command>
```

For `dub`, `luarocks`, `ansible`, `bicep`, `fpm`, `powershell`, `terraform`, `zig` and unusual versions there is no command, so the line says to edit the manifest and run `dx update`. Refresh in-range versions with `dx update --apply <set>`. A Maven artifact resolved to a different version than asked prints as `overridden`.

dx never sends a private package name to a public registry: it reads each package's registry from the lock file (the [Go settings](dependency-sets.md#go) for `go`) and prints `unknown (<reason>)` for the others. Declare private packages by hand before using [`dx add`](add.md). Mirrors go in [Registry mirrors](audit.md#registry-mirrors).

What gets compared, where it isn't obvious:

| Set          | What dx compares                                                                                                                  |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| `apt`        | Nothing. It pins a whole snapshot.                                                                                                |
| `bazel`      | `bazel_dep` versions against the Bazel Central Registry, and `.bazelversion`. Skips overrides, and `rules_dx` (run `dx upgrade`). |
| `cabal`      | `build-depends` at their freeze pin against Hackage. Skips packages that ship with GHC.                                           |
| `deno`       | Nothing.                                                                                                                          |
| `go`         | With no tagged version, the proxy's `@latest`. A module with only prerelease tags is `unknown`.                                   |
| `maven`      | `gradle/libs.versions.toml` against Maven Central. Stays on the same platform suffix, such as `-android` or `.jre8`.              |
| `nuget`      | `PackageVersion` entries. Also lists versions that are in range.                                                                  |
| `ruby`       | Versioned `gem` lines. Also lists versions in range.                                                                              |
| `swiftpm`    | Pins against the newest GitHub version tag, or `unknown` when there is none.                                                      |
| `zig`, `fpm` | Dependencies pinned to a version tag, against their repository's tags.                                                            |

### Built-in selectors

These also run with no selector:

- `github-actions` checks every `uses:` pin in `.github/workflows`; `github-actions:<owner>/<repo>` checks one.
- `bazel` checks Bazel modules and `.bazelversion`; narrow with `bazel:<module>` or `bazel:.bazelversion`.
- `containers` compares each `oci.pull` digest with the image's `latest` tag; `containers:<name>` checks one.
- `pins` checks the versions and downloads in `pins.json` files.

`bcr:newest` doesn't run by default. It is for a rules_dx checkout and writes `core/modules/bcr_newest.json`.

Set `GH_TOKEN` or `GITHUB_TOKEN` to raise GitHub's rate limit.

### Pins

`pins` checks every `pins.json` that a `<dir>/lang.json` lists; `pins:<path>` checks any other. Each `archives` or `tools` entry is one package, `pins:<path>#<name>`, followed to its GitHub release. A file with `cells` is one package, and a file with a `suite` follows Ubuntu snapshots. Entries dx can't follow are listed with the reason, and you change them by hand.

New downloads are checked against the publisher's checksum when there is one, and a mismatch fails. `--apply` and pull requests say where each digest came from.

### Unused and missing dependencies

`--outdated` also compares what your manifests declare with what your targets depend on. It doesn't read your sources, so run `dx generate --apply` first.

```text
unused: npm: left-pad (declared in web/package.json:12): no target uses it; if needed, add //web:node_modules/left-pad to deps or data
missing: <set>: <name> (used by <label>); add it with `dx add` or to the manifest by hand
```

A script, plugin or type package that no target lists in `deps` or `data` shows as unused, so add its label to the target that needs it. A Maven library that no source imports, such as a JDBC driver or a logging backend, goes in the `runtime` or `testRuntime` bundle instead, and `dx generate --apply` adds it to your binaries and tests. Peers, binaries, what a used Maven artifact brings in, `phpunit/phpunit` and every gem of a `ruby.lock` hub you depend on as a whole count as used. `bicep` isn't checked. When dx can't tell (for example the package is named in `MODULE.bazel`, a script or a CI file) it prints `not checked:`, and `--prune` keeps it. JSON emits `update_unused`, `update_missing` and `update_unchecked`.

A stale `pnpm-lock.yaml` fails the run; `dx update --apply <set>` refreshes it. Any unused or missing entry exits `1` unless `--fail-on=error`.

### Exit codes of `--outdated`

| Code | Meaning                                                                                                                          |
| ---- | -------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Lookups finished, also with outdated packages.                                                                                   |
| `1`  | A lookup failed (including `--offline`), Bazel couldn't read the BUILD files, or an unused or missing entry reached `--fail-on`. |
| `2`  | Usage or scope error, or `invalid_config`.                                                                                       |
| `36` | dx could not read a manifest or lock, start Bazel, or reach a registry.                                                          |

## Pull requests

```sh
dx update --pr
dx update --pr --automerge=none --max-prs=2
dx update --pr --allow-major --automerge=none bazel:rules_php
```

You need `git`, a clean working tree on the base branch, and a token (`GH_TOKEN`, `GITHUB_TOKEN` or `gh auth token`). `GITHUB_API_URL` and `GITHUB_REPOSITORY` are honored.

Each set gets one pull request on `dx-update/<set>`; a `set:package` selector gives the package its own, on `dx-update/<set>--<package>`. Name Bazel modules to include them (`bazel` or `bazel:rules_php`). Sets dx can't edit, such as `terraform`, are skipped.

For each set, dx resets the branch to the base, updates the chosen packages one by one, runs `dx check` (tests included), commits, pushes with `--force-with-lease`, then creates or updates the pull request. If a check fails with several packages, dx bisects and leaves out the ones that break it. The exit code is then `1`, and the rest is still published. Sets that have waited longest go first.

### Auto-merge

`--min-age` can't apply to a version with no publish date; the body says `age unknown`. dx turns on squash auto-merge when your repository allows it and the base branch requires a status check or workflow. Otherwise the line says why not. Prereleases are never merged automatically, and for `0.x` a minor bump counts as major. When dx can't turn auto-merge off on an open pull request, that pull request can still merge by itself: the line is an error that says why, and the exit code is `1`, or `36` for a network failure.

### Pull request text

The body lists each `old -> new` with registry, compare and release links, and the changed lock files. A lock tool can also move, add or remove another package that the update needs. The body lists each one under `The lock tool also moved`, and `--automerge` counts it: a new package or a new prerelease needs `all`. `--min-age` doesn't check the age of these packages. When dx can't read a changed lock file, the body says so, and only `--automerge=all` merges it.

### Skipped updates

`skipped <set>:<package> <old> -> <new>: <reason>` means `major` or `too new`. A version that fixes an advisory or drops a [patch](#patches) is never too new. Skips don't change the exit code. If the token can't create pull requests, enable "Allow GitHub Actions to create and approve pull requests".

### Export

`dx check` runs the new code, so don't give that job a write token. Export instead, and publish from a second job:

```bash
dx update --pr --export=/tmp/updates
```

`<dir>` must be absolute and outside the workspace. Each set gets `<dir>/<branch>/changes.patch` (for `git apply --index`) and `update.json` with the title, body and whether to merge, or `close` with the closing comment. A folder without `update.json` is incomplete: ignore it.

### Stale pull requests

dx closes its own open `dx-update/<set>` pull requests that have no updates left, and deletes the branch. Pull requests from forks are left alone.

### Exit codes of `--pr`

| Code | Meaning                                                                                            |
| ---- | -------------------------------------------------------------------------------------------------- |
| `0`  | Every set published, unchanged or closed, or nothing outdated.                                     |
| `1`  | A set, package, check, close or lookup failed, or dx could not parse a manifest or lock.           |
| `2`  | Usage or scope error, or `invalid_config`.                                                         |
| `36` | dx could not read or write a file, start Bazel or `git`, download the advisories, or reach GitHub. |

### Generated files

In a rules_dx checkout, a pull request that bumps a Bazel module or `pins` also runs `//core/modules:update_all`. After changing a pin by hand, run `dx generate --apply`.

### Patches

In a workspace with `patches/upstream.py`, dx drops a patch from a `single_version_override` once every fix its `Upstream:` line names is merged or released at or below the new version.

## Widen or add one package

```sh
dx update --apply crates:anyhow 1.0.100
dx update --apply go:github.com/google/go-cmp 0.7.0
dx update --apply bazel:rules_cc 0.3.0
dx update --apply web:vue 3.5.42
```

A `set:package` and a version move that requirement to the new version. To declare a new package, use [`dx add`](add.md). Versions start with a digit or `v` and a digit, or are a commit SHA; `containers` takes `sha256:<64 hex>`. `ansible`, `apt`, `bicep`, `dub`, `fpm`, `luarocks`, `terraform` and `zig` can't do this (`update_widen_failed`).

Without `--apply`, it exits `0` if the version is already declared and `1` (`update drift`) if not.

| Set              | Edit                                                                                                                                        |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `bazel`          | `bazel_dep` and its `single_version_override` version, keeping patches and `# floor:` lines.                                                |
| `containers`     | The `oci.pull` digest.                                                                                                                      |
| `github-actions` | The commit SHA at every use of the action. A tag is resolved for you; `# v4` comments follow. `--offline` needs a SHA.                      |
| `pins`           | Version, URLs and sha256 in `pins.json`. `pins:<path>#<archive>` moves one entry.                                                           |
| `cargo`          | Every manifest that declares the crate, keeping the operator. Other locked versions stay.                                                   |
| `cabal`          | The `build-depends` bound, moving that package as far as the others allow. Otherwise update the whole set.                                  |
| `composer`       | `composer.json` constraint, keeping the operator.                                                                                           |
| `cpan`           | The `cpanfile` `requires` line, keeping the operator.                                                                                       |
| `go`             | The `go.mod` `require` line and `go.sum`. The `go` line rises if needed.                                                                    |
| `hex`            | The requirement in `mix.exs`, keeping the operator.                                                                                         |
| `julia`          | `[compat]` in `Project.toml`. See [julia](dependency-sets.md#julia).                                                                        |
| `maven`          | `gradle/libs.versions.toml`. Use `<set>:<group>:<artifact> <version>`.                                                                      |
| `npm`, `uv`      | `package.json` or `pyproject.toml`. An npm range becomes the exact version; `catalog:` and `workspace:` stay. `uv` keeps its operator.      |
| `nuget`          | `Directory.Packages.props`, keeping exact brackets.                                                                                         |
| `opam`           | The `.opam` `depends:`. See [opam](dependency-sets.md#opam).                                                                                |
| `pub`            | `pubspec.yaml`. A `>=a <b` range gets the new lower bound and, if needed, the next breaking upper bound. See [pub](dependency-sets.md#pub). |
| `ruby`           | The Gemfile line.                                                                                                                           |
| `swiftpm`        | `from:` or `exact:` in `Package.swift`. See [swiftpm](dependency-sets.md#swiftpm).                                                          |

A requirement that isn't one plain version, such as `>=2,<3`, `<3`, `>1`, `1.2.*`, an `npm:` alias or a Git address, is refused with the line number. Change those by hand. A pub `>=1.0.0 <2.0.0` range is the exception.

After the edit dx refreshes the lock. If that fails, it keeps your edit, restores the lock and prints the next command; for `pins`, it puts all files back. If another Bazel dependency needs a newer `bazel_dep` than you asked for, dx puts your files back and names that version (not checked with `--offline`). After `bazel`, `containers` or `github-actions` changes, review the diff and run `bazel build //...`.

JSON emits `add_declared` or `update_widened`, then `update_set_success` or `update_failed`.

### Exit codes for one package

| Code | Meaning                                                               |
| ---- | --------------------------------------------------------------------- |
| `0`  | Success.                                                              |
| `1`  | A pending change without `--apply`, or an operational failure.        |
| `2`  | Usage or scope error, an unknown set, or `invalid_config`.            |
| `36` | dx could not read or write a file, start a tool, or reach a registry. |

## Tool Resolution

`dx tool_resolve` prints the path of a tool that rules_dx pins, for example to set `DX_UV_BIN`:

```sh
dx tool_resolve --label @rules_dx//core/quality/artifacts:gitleaks --var DX_GITLEAKS_BIN --print
```

| Flag                | What it does                                                                                             |
| ------------------- | -------------------------------------------------------------------------------------------------------- |
| `--label <label>`   | Pinned tool label. Required.                                                                             |
| `--var <name>`      | Variable that receives the path. Required.                                                               |
| `--bazel <path>`    | Bazel binary. Default `bazel`.                                                                           |
| `--workspace <dir>` | Directory for the inner Bazel commands. Default `BUILD_WORKSPACE_DIRECTORY`, else the current directory. |
| `--env-file <path>` | File that receives `VAR=path`. Default `GITHUB_ENV`.                                                     |
| `--print`           | Prints `VAR=path` instead of writing a file.                                                             |
| `-- <args>`         | Passed to the inner `bazel cquery` and `bazel build`.                                                    |

It exits `0` on success, `1` on failure (`tool_resolve_failed`) and `2` on bad flags.
