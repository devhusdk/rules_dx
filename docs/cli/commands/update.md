# `dx update`

Use `dx update` to check that your lock files are current, move your dependencies to newer versions, and open pull requests for the updates.

```sh
dx update
dx update --outdated
dx update --apply
```

The first command checks and writes nothing. The second lists packages that have a newer version. The third writes the updates. Review them with `git diff`, then run `dx check`.

dx updates one [dependency set](dependency-sets.md) at a time. A dependency set is one lock file plus the manifests it locks, such as `Cargo.lock` and `Cargo.toml`. To move only some of your dependencies, name a set or a package:

```sh
dx update --apply go
dx update --apply --prune crates
dx update --apply crates:anyhow 1.0.100
dx update --pr crates
```

Each set also has three targets, such as `crates.update`, `crates.license` and `crates.security`, where your BUILD files declare the set. `bazel run` on one runs `dx update`, `dx license` or `dx security` on that set. `dx generate --apply` writes them.

```sh
bazel run //:crates.update
bazel run //:crates.update -- --apply
```

## MODULE.bazel.lock

`MODULE.bazel.lock` records which versions of your Bazel modules the build uses. Run `dx update` with no selector, for example in CI, to check that it is current:

```sh
dx update
dx update --apply
```

The check runs `bazel mod deps --lockfile_mode=error` and writes nothing. `--apply` runs `bazel mod deps --lockfile_mode=update` and keeps the new file. With selectors, `--apply` refreshes the file only when it updated a set, and a check skips it. `--offline` skips it too. With no lock file, dx prints `not checked:` or `not updated:` with the command that creates it, and JSON emits an `update_unchecked` notice. The exit code is unchanged.

### Registries

The lock records the registry of every module, so it must not depend on one machine. A registry counts as the repository's own when the root `.bazelrc`, or a file in the repository that it imports, sets it. `user.bazelrc` and imported files that git ignores do not count. If an outer repository ignores the whole workspace, only the ignore rules of the workspace itself decide.

A registry can also come from `~/.bazelrc`, the system `bazel.bazelrc`, a file in `BAZELRC`, `user.bazelrc` or the command line. Then these commands stop, leave `MODULE.bazel.lock` alone and name the file and line:

- `dx update --apply`, also when `dx update --pr` runs it, before it refreshes the lock. Updated sets keep their changes.
- `dx generate --apply`, and the generate step of `dx check --apply` and `dx init --apply`, before that step runs Bazel.
- `dx init --apply`, before it refreshes the lock for a new `.bazelversion`. It puts `.bazelversion` back.
- `dx upgrade --apply`, before it writes a file.

No other command checks. `dx build`, `dx test` and plain `bazel build` can still write such a registry to the lock, unless `--lockfile_mode` is `error` or `off`.

To go on, list the registries this repository uses in its `.bazelrc`:

```text
common --registry=https://bcr.bazel.build
```

- Bazel asks the registries in order, and a registry from `~/.bazelrc` comes after yours. dx then writes the lock as usual. A module that none of your registries has still comes from the one in `~/.bazelrc`.
- A registry in the system file, or in a `user.bazelrc` imported above your `--registry` lines, comes before yours. Remove it there, or list the same registries first in the repository's `.bazelrc`.
- [`dx init --apply`](init.md#bazel-preset) adds this line when it adds the preset import and the repository sets no `--registry` of its own. No other command adds a registry.

## Usage

```text
dx update [--apply [--prune]] [--offline] [selector ...]
dx update --outdated [--fail-on info|warning|error] [selector ...]
dx update --pr [--automerge=none|patch|minor|all] [--min-age=<days>] [--allow-major] [--max-prs=<n>] [--export=<dir>] [selector ...]
dx update [--apply] [--offline] <set:package> <version>
dx update --apply <set:package>
```

## Flags

| Flag                                                         | What it does                                                                                                                         |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| `--apply`                                                    | Writes the updates instead of only checking.                                                                                         |
| `--prune`                                                    | Needs `--apply`. Removes unused dependencies from the manifests. Not with `--pr`.                                                    |
| `--outdated`                                                 | Lists packages whose newest stable version is outside the declared range. Not with `--apply` or a version.                           |
| `--pr`                                                       | Opens or refreshes one pull request per dependency set. Not with `--outdated`, `--apply`, `--offline` or a version.                  |
| `--automerge=none\|patch\|minor\|all`                        | Auto-merge level. Default `patch`. Needs `--pr`.                                                                                     |
| `--min-age=<days>`                                           | Skips versions published fewer than this many days ago. Default `7`. `0` turns it off. At most `36500`. Needs `--pr`.                |
| `--allow-major`                                              | Includes major version updates. Needs `--pr`.                                                                                        |
| `--max-prs=<n>`                                              | Opens no new pull request once `n` `dx-update/` pull requests are open. Default `5`. Needs `--pr`.                                   |
| `--export=<dir>`                                             | Writes each update to this directory and changes nothing on GitHub. Needs `--pr`. See [Export](#export).                             |
| `--offline`                                                  | Runs without network. A set that cannot run offline fails with `offline_required`.                                                   |
| `--fail-on info\|warning\|error`                             | Needs `--outdated`. Unused and missing dependencies are warnings, so `warning` (the default) and `info` exit `1` when any is listed. |
| `--bazel-startup-option <token>`                             | Passes one Bazel startup option to every Bazel run. Repeatable. Takes `--output_base=<path>` or `--output_user_root=<path>`.         |
| `-o`, `--output text\|json`                                  | Sets the output format. Default `text`, or `json` when a coding agent runs dx. JSON streams events while the command runs.           |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color` | [Global flags](README.md#global-flags).                                                                                              |

`--report` and options after `--` exit `2`.

## Selectors

- A set name, such as `crates` or `go`.
- `set:package`, such as `web:vue`, to limit the run to one package.
- A lock file or manifest, such as `apps/rs/Cargo.lock`, for the set that owns it.
- A target, such as `//apps/web:server`, for the sets the target uses, wherever their lock files are.
- Any other file, such as `apps/web/server.ts`, for the sets used by the targets that own the file.
- A folder, such as `apps/web` or `//apps/web/...`, for the sets used by the targets in it.
- `//...` for every set.
- The built-in names `bazel`, `containers`, `github-actions` and `pins`.

With no selector, dx takes every set that your `MODULE.bazel` declares. `MODULE.bazel` is the file in the workspace root that lists the Bazel modules you use. With no set in it, `dx update` exits `2` with `no dependency sets`, or it names the manifests that have no lock and tells you to run `dx generate --apply`. `--outdated` and `--pr` with no selector still run then, and check the built-in names. A selector that is not a set, a file or a target exits `2` and lists the set names. A file that no target owns exits `2` too.

```sh
dx update //apps/web:server     # check the sets this target uses
dx update --apply apps/web      # update the sets the targets in this folder use
dx update --outdated apps/web   # list newer versions in those sets
```

- dx updates each selected set as a whole, so targets outside the folder you pass can get new versions too.
- dx prints `not checked:` with the reason when a target or folder uses no set, or when a folder holds the lock file or manifest of a set that none of its targets use. JSON emits an `update_unchecked` notice. The exit code is unchanged. To update such a set, pass its name.
- dx selects the sets before it edits anything. If Bazel cannot read your BUILD files, the command fails and writes nothing. If a package needs a download first, the error gives the `dx fetch` command to run.
- dx treats folders with `# dx:exclude`, and toolchains, as [`dx security` does](audit.md#scopes).

## Check and apply

A check validates the selected sets and writes nothing. `--apply` refreshes the locks. This is the only check that your lock files are current: `bazel build` and `dx check` do not look.

- `--apply` runs the pinned tool of each set, such as cargo, pnpm or uv. [Dependency Sets](dependency-sets.md) says what runs for each.
- `uv`, `ruby`, `cabal` and `cpan` sets run their lock tool in check mode: current, or failed when stale.
- `ansible`, `bicep`, `dub`, `fpm`, `luarocks`, `nuget`, `terraform` and `zig` sets run their pinned resolver: a check passes `--check` and fails the set when the lock is stale; `--apply` rewrites the lock. `--offline` fails with `offline_required`, and a `set:package` selector is refused, except for `dub` and `fpm`. For `fpm`, `--apply` also moves each git dependency without a `tag` or `rev` to the newest commit of its branch. For `luarocks`, it moves each rock to the newest version that the rockspec allows.
- `apt` sets move with the snapshot in `MODULE.bazel`, so `dx update` has nothing to do for them.
- `go` sets compare a freshly generated `go.sum` with the committed one.
- A check covers a whole lock file, so most sets report `unsupported` for `set:package` without `--apply`. Name the set: `dx update composer`.
- Built-in names such as `github-actions` are not dependency sets. `dx update` refreshes nothing for them and exits `2`. Use `--outdated`, `--pr` or a version.
- Sets dx cannot check report `unsupported` and fail the run. Refresh them with `dx update --apply <set>`. A bare `dx update` exits `1` when any set is unsupported.
- Checks that run Bazel restore any manifest or lock they changed and fail the set with `check_wrote`, naming the restored paths.
- When a set fails under `--apply`, dx puts its manifests and locks back as they were and names them in the failure line: `<paths> (restored)`. The other sets keep their updates. If dx cannot put a file back, the line names the file and what to do.
- When no set was updated, dx also puts `MODULE.bazel.lock` back. When `--prune` fails, it puts every selected set back. Both print `dx: update_restored: <paths> (restored)` on stderr.
- When the updated sets are fine but `MODULE.bazel.lock` cannot be refreshed, the run fails, restores that file and prints the `bazel mod deps` command to run after you fix the error.
- If you stop dx during an update, it restores nothing. Review the changes with `git diff`.
- A check with `--offline` runs without downloads for `cargo`, `npm` and `uv` sets, for `maven` sets whose lock rules_jvm_external wrote, and for Flutter `pub` sets. A `composer` check ignores the flag. The other sets fail with `offline_required`.
- For every set, `--apply --offline` fails with `offline_required`, unless [Dependency Sets](dependency-sets.md) says otherwise.

### Prune

`--prune` deletes the declarations that `--outdated` lists as `unused:`, then refreshes the locks. It deletes an entry only when the entry has its own line. An entry that shares its line with others, or that spans several lines, stays, and you remove it by hand:

```text
dx: update_unpruned: <set>: <name> (<manifest>:<line>): the entry shares its line with others or spans several lines; remove it by hand
```

Before it deletes anything, dx checks that your BUILD files are current. If `dx generate` has pending changes, no manifest is changed and the run fails. Run `dx generate --apply` first. `--prune` also fails when Bazel cannot read your BUILD files, and dx then puts your manifests back as they were. Packages that dx could not check stay, and each prints `dx: update_unchecked:` with the reason. Each removal prints on stderr:

```text
dx: update_pruned: <set>: <name> (removed from <manifest>:<line>): no target used it; if needed, declare it again and add <label> to deps or data
```

## Output

JSON emits these events:

- `command_started`.
- One event per set. A `notice` is `update_set_success`, `update_set_current` or `update_set_pinned`. An `error` has a code such as `update_failed`, `update_set_unsupported`, `check_wrote`, `offline_required` or `backend_unavailable`.
- An `update_unchecked` notice, when dx left out part of what you [selected](#selectors).
- For `MODULE.bazel.lock`, a notice `update_set_current` or `update_set_success`, or an error: `lock_stale` when the check finds it out of date, `lock_failed` when Bazel cannot check it, and `update_failed` when it could not be refreshed. `lock_stale` also covers an error in `MODULE.bazel` that Bazel reports the same way.
- An `update_recovery` notice with the commands to run next, when a set failed or is unsupported.
- `command_finished`.

A run that fails before it reaches the sets, for example because of an unknown set, emits one `error` and `command_finished`.

Text prints `dx: <code>: <message>` on stderr per failure, then a count of the updated, current, pinned, unsupported and failed sets, which `--quiet` hides. A run with a failed or unsupported set prints the rerun command: `dx update --apply <sets>` after `--apply`, or `dx update <sets>` after a check. If other sets were updated, it also prints `git checkout -- <paths>` with the files they changed, in case you want to discard them. When a check finds a missing lock, or its check tool exits nonzero, the set's failure line also names `dx update --apply <set>`, which creates or refreshes the lock; after `--offline` it also suggests rerunning the check online, since a stale lock and an uncached input fail the same way. A failed `set:package` selection reruns with the same selection; an unsupported one reruns the whole set.

## Exit codes

| Code | Meaning                                                                                                                                                                                                                                                              |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                                                                                                                                                                             |
| `1`  | A set is unsupported or failed; a stale `MODULE.bazel.lock`; a pending widen without `--apply`; a failed lookup; an unused or missing dependency at `--fail-on`; a refreshed `MODULE.bazel.lock` with an entry other than `general`; or another operational failure. |
| `2`  | Usage or scope error, an unknown set, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load.                                                                                                                                        |
| `36` | A read or write failure, a tool that dx finds but cannot start, a `git` that cannot start or times out, or a registry that dx cannot reach.                                                                                                                          |

A manifest that dx cannot parse, a missing or non-UTF-8 manifest, `.bazelversion`, workflow directory or commit JSON file, a refused edit, a dirty working tree, a `git` that exits nonzero, and a GitHub request that is refused all exit `1`.

## Outdated

```sh
dx update --outdated
dx update --outdated crates
dx update --outdated github-actions bazel:.bazelversion
```

`--outdated` reads registries and writes nothing. It asks Bazel which dependencies your targets use, but builds none of them. For an `opam` set it runs the pinned opam through Bazel to get a copy of the opam package list, unless `DX_OPAM_SNAPSHOT_DIR` names one. It ignores yanked versions and prereleases. It never lists a version older than your requirement allows. It skips path, git, workspace and renamed entries; the npm specs `workspace:`, `file:`, `link:`, `portal:`, `catalog:`, `npm:`, `git`, `github:`, `http`, `owner/repo` and dist-tags such as `latest` or `next`; and PyPI direct references or requirements without a version specifier.

When a manifest has merge conflict markers, the lookup of its set fails and names the file. Resolve the conflict, then run it again.

Each set is checked against the public registry of its language, except `apt`. An `apt` set pins a whole archive snapshot, so it prints `<set>: --outdated does not cover this set yet`, and JSON emits an `update_outdated_unsupported` warning. A `set:package` selector limits the lookup.

dx does not send the name of a private package to a public registry. For `cargo`, `composer`, `hex`, `julia`, `maven`, `npm`, `nuget`, `pub`, `ruby` and `uv` sets it reads the registry of each package from the lock file. For `ansible`, `bicep`, `fpm`, `powershell`, `terraform` and `zig` sets it reads the download address of each package from the lock file. For `go` sets it reads the [Go settings](dependency-sets.md#go) of the project. A package from another registry or from Git, or one that the lock file does not list, prints `<set>:<package>: unknown (<reason>)`. For a `go` set that `dx update` does not support, such as one with `GOPRIVATE`, dx looks up nothing and reports the reason as an error. A package that neither the manifest nor the lock file lists is different: with [`dx add`](add.md) and no version, dx looks its name up in the public registry. Declare private packages by hand first. If your registry only mirrors the public one, list it under [Registry mirrors](audit.md#registry-mirrors).

This table says what dx reads and skips where that is not obvious:

| Set          | What dx compares                                                                                                                                                                                                                                                                                                                                                                         |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ansible`    | Collections of the lock file against galaxy.ansible.com.                                                                                                                                                                                                                                                                                                                                 |
| `bazel`      | Each `bazel_dep` in `MODULE.bazel` against the Bazel Central Registry. Skips modules with a path, git or archive override, and modules that an included file overrides. Skips `rules_dx`: run `dx upgrade`.                                                                                                                                                                              |
| `bicep`      | Modules of the lock file against the tags on mcr.microsoft.com.                                                                                                                                                                                                                                                                                                                          |
| `cabal`      | `build-depends` of the `.cabal` file next to `cabal.project`, at their `cabal.project.freeze` pin, against the newest non-deprecated version on `hackage.haskell.org/package/<name>/preferred`. Skips the packages that ship with GHC, such as `base`, and `--apply` with a version refuses them.                                                                                        |
| `composer`   | Direct `require` and `require-dev` of `composer.json`, at their `composer.lock` version, against `repo.packagist.org/p2/<vendor>/<name>.json`. Skips `php`, `ext-*` and packages missing from the lock.                                                                                                                                                                                  |
| `cpan`       | `requires` modules of `cpanfile` against the latest release on MetaCPAN.                                                                                                                                                                                                                                                                                                                 |
| `dub`        | Selections of `dub.selections.json` against `code.dlang.org` (`/api/packages/<name>/latest`). Skips branch pins such as `~master`. Prints no apply command.                                                                                                                                                                                                                              |
| `fpm`        | Git dependencies of the lock file that are pinned to a version tag, against the version tags of their GitHub repository.                                                                                                                                                                                                                                                                 |
| `go`         | Direct `require` lines of `go.mod` against proxy.golang.org. Skips indirect and replaced modules. With no tagged version, compares the proxy's `@latest`. With only prerelease tags, prints `unknown`. A failed request for a publish date is a failed lookup.                                                                                                                           |
| `hex`        | `packages` of `hex.lock.json` against hex.pm.                                                                                                                                                                                                                                                                                                                                            |
| `julia`      | `[deps]` of `Project.toml`, as locked in `Manifest.toml`, against the General registry (`Versions.toml`). Skips standard libraries without a locked version.                                                                                                                                                                                                                             |
| `luarocks`   | Packages of `luarocks.lock.json` against luarocks.org. Prints no apply command.                                                                                                                                                                                                                                                                                                          |
| `maven`      | Entries of `gradle/libs.versions.toml`, at their locked version, against Maven Central. Ignores snapshot, alpha, beta, rc and milestone versions. A version pinned to a platform, such as `-android`, `-jre` or `.jre8`, moves only to a version for the same platform. Ignores old date versions such as `20040616` when the library also has other versions, unless you pinned a date. |
| `npm`        | `dependencies`, `devDependencies` and `optionalDependencies` against the npm registry.                                                                                                                                                                                                                                                                                                   |
| `nuget`      | `PackageVersion` entries of `Directory.Packages.props` against nuget.org. Lists the newest stable version also when in range.                                                                                                                                                                                                                                                            |
| `opam`       | Packages of the set's locks against the opam package list.                                                                                                                                                                                                                                                                                                                               |
| `powershell` | Modules of the lock file against the PowerShell Gallery.                                                                                                                                                                                                                                                                                                                                 |
| `pub`        | Packages of `pubspec.lock` against pub.dev.                                                                                                                                                                                                                                                                                                                                              |
| `ruby`       | Versioned `gem` lines of the Gemfile against rubygems.org. Lists the newest version also when in range.                                                                                                                                                                                                                                                                                  |
| `swiftpm`    | Pins against the newest semver tag on GitHub. Reads more pages of tags until one holds a version. With no version tag, prints `unknown`.                                                                                                                                                                                                                                                 |
| `terraform`  | Providers of the lock file against registry.terraform.io or registry.opentofu.org.                                                                                                                                                                                                                                                                                                       |
| `uv`         | `project.dependencies`, `project.optional-dependencies` and `dependency-groups` against PyPI.                                                                                                                                                                                                                                                                                            |
| `zig`        | Archives of the lock file that are GitHub version tags, against the version tags of the repository.                                                                                                                                                                                                                                                                                      |

Built-in selectors also run with no selector, except `bcr:newest`:

- `github-actions` checks every remote `uses:` pin in `.github/workflows`. `github-actions:<owner>/<repo>` checks one repo. A pin is read from its tag (`@v4`) or from a trailing comment (`@<sha> # v4.1.0`).
- `bazel` checks the Bazel modules and `.bazelversion`. `bazel:<module>` checks one module, and `bazel:.bazelversion` only `.bazelversion`. Both skip the patched Bazel that `dx init` pins, which `dx upgrade` moves.
- `containers` compares each `oci.pull` digest in `MODULE.bazel` with the current digest of the image's `latest` tag. `containers:<name>` checks one pull.
- `pins` checks the versions and downloads in `pins.json` files. See [Pins](#pins).
- `bcr:newest` is for a rules_dx checkout. It writes `core/modules/bcr_newest.json`: the newest stable version in the Bazel Central Registry (BCR) of each `bazel_dep` in `MODULE.bazel`. Modules with a `local_path_override`, `git_override` or `archive_override` are left out.
- Private packages, pins with no readable version, repos with no release, modules that are not in the Bazel Central Registry, Java libraries that are not on Maven Central, quality tools released elsewhere, and `pins.json` entries and keys dx cannot follow print `<set>:<package>: unknown (<reason>)`, or emit an `update_outdated_unknown` warning in JSON, with `--outdated` and with `--pr`. The exit code is unchanged.
- Set `GH_TOKEN` or `GITHUB_TOKEN` to raise GitHub's limit of 60 requests an hour. The token goes to `api.github.com` only.

Text prints one line per package: `<set>:<package> <current> -> <latest> (published <time>): <command>`. `dub`, `luarocks`, `ansible`, `bicep`, `fpm`, `powershell`, `terraform` and `zig` sets, and packages or versions that `dx update` does not accept, such as `RELEASE230`, have no apply command, so the line says `edit the dependencies in <manifest>, then run dx update`. JSON emits `command_started`, one `update_outdated` notice per package (`scope` is `<set>:<package>`, `related_command` is `dx update <set>:<package> <version>`, absent when there is no apply command), the warnings this section names, one `update_outdated_lookup_failed` error per failed lookup, `update_unused`, `update_unchecked` and `update_missing` notices, and `command_finished`. A failed lookup is also printed on stderr.

Apply a listed version with `dx update <set>:<package> <version> --apply`, except for the lines without an apply command. Refresh in-range versions with `dx update --apply <set>`.

When a `maven` resolution picked another version than an artifact asks for, text prints `<set>:<group>:<artifact>: overridden (...)`, and JSON emits an `update_outdated_overridden` warning. Both name the two versions. The exit code is unchanged.

### Pins

`pins` checks each `pins.json` a top-level `<dir>/lang.json` lists. `pins:<path>` also checks a `pins.json` that no `lang.json` lists, such as `core/jammy/pins.json`.

What counts as one package:

- A file with `cells` is one package, `pins:<path>`, against the latest GitHub release or gem.
- Each `archives` or `tools` entry is one package, `pins:<path>#<name>`. dx follows the first of its URLs that names a GitHub release tag holding its `version`, wherever that URL is in the list. An entry with no such URL is skipped, and the output names it with the reason.
- Every other top-level key that holds a SHA-256 or a version, such as `playwright` in `typescript/pins.json`, is skipped the same way. Change it by hand.
- A file with a `suite` pins Ubuntu packages. Its version is the date of the `snapshot.ubuntu.com` archive they come from. It is listed when a pinned package changed since.
- In a rules_dx checkout, `pins` also checks the quality tools in `core/quality/artifacts/pins.json`. Each tool is one package, `pins:<path>#<tool>`, against the latest release on GitHub or PyPI, whichever its `release_page` names.

How dx reads a release:

- A tag may write the version with another separator or with none, such as `2026-09-27` for `20260927`.
- A newer version with no publish date is a failed lookup.
- A GitHub release is as new as its newest asset, so an asset that is replaced starts `--min-age` again.

How dx checks a download:

- It must match the SHA-256 its publisher lists: the digest of a GitHub release asset, the checksum rubygems.org lists, the build list of `builds.hex.pm`, or the `.sha256` file of `archive.apache.org` and `dl.static-php.dev`. A download that does not match is an error.
- A download with no listed SHA-256 is pinned as it is. When the pinned download had a published checksum and the new one has none, the update fails.
- `--apply` and the pull request say where each digest comes from: `GitHub digest`, `publisher checksum` or `own download compared with nothing`. For a quality tool, the source is the `checksum_source` in `core/quality/artifacts/tools.lock.json`, when it has one.

### Unused and missing dependencies

`--outdated` also compares what you declare with what your targets use. It asks Bazel for the direct inputs of every target in the workspace, and looks each label up in the lock file of the hub: the Bazel repository that holds a target for every locked package. dx does not read your sources for this, so run `dx generate --apply` first: it writes the `deps` that your imports need.

Unused dependencies:

- Every set except `bicep` is checked, in the same way for every language. JSON emits an `update_unused` warning with `scope` `<set>:<name>`.
- An entry is unused when no target depends on its label. For `npm` that is its `node_modules` label, for the others its label in the hub. dx reads the direct inputs without loading their dependencies, so `build.rs` and `select` branches count. A crate also counts as used through its binary tool label (`@crates//ripgrep__rg`), and an npm package through the ESLint config that imports it. The dependencies of a workspace package count as used when a target uses that package.
- A Maven artifact also counts as used when a target uses something it brings in and no used artifact brings in too, and what it brought in is then not listed as missing. The JUnit engine and launcher and the `kotlin-test` framework that dx adds to the lock are not listed as missing. `phpunit/phpunit` counts as used, because `php_test` brings its own PHPUnit.
- An `npm` package that a used package needs as a peer counts as used too, also when the peer is optional. dx reads the peers from `pnpm-lock.yaml`.
- When a target depends on the whole bundle of a `ruby.lock` hub, such as `@gems`, every gem in it counts as used.
- The line names the label to add if you need the package:

  ```text
  unused: npm: left-pad (declared in web/package.json:12): no target uses it; if needed, add //web:node_modules/left-pad to deps or data
  ```

- A script, plugin or type package that no target lists in `deps` or `data` shows as unused. Add its label to the target that needs it.
- `path` dependencies, workspace members and indirect `go.mod` lines are never reported. The entries of a workspace member are checked when its file is one of the [manifests of the set](dependency-sets.md#dependency-sets).
- When dx cannot tell, it prints `not checked:` with the reason, and JSON emits an `update_unchecked` notice. `--prune` keeps the package, and the exit code does not change. It happens when:
  - a package has no label in the hub, or `MODULE.bazel` has no `use_repo` for the hub;
  - the set has no lock file;
  - there are no targets under the directory of the manifest;
  - a target uses a label of the hub that matches no locked package;
  - `MODULE.bazel`, a file it includes, `.bazelrc`, a script or a CI file names the package. A script is a shell, batch or PowerShell file, a `Makefile`, a `justfile` or a `Dockerfile`. A CI file is one under `.github/`, `.buildkite/` or `.circleci/`, or `.gitlab-ci.yml` or `azure-pipelines.yml`;
  - a Rust crate lists `features` and another crate depends on it, because you may declare it only to turn those on;
  - a script in `package.json` may run a program of the package, or `composer.json` has scripts or allows plugins;
  - `requirements.yml` lists Ansible roles, which dx does not lock;
  - `pnpm-lock.yaml` may lack a package on purpose (see below).

  ```text
  not checked: npm: tools/package.json: no targets under tools
  ```

- When dx cannot read a manifest or a lock file it needs, the run fails and names the file. It does not report the packages as unused.
- The run also fails when a `package.json` declares a package that `pnpm-lock.yaml` does not list yet. The error names the lock and the package. Run `dx update --apply <set>` to refresh the lock, then run your command again.
- A package that pnpm leaves out because you told it to does not fail the run. dx reads this from `pnpm-lock.yaml`:
  - the package has the value `"-"` in `overrides`;
  - it is optional and `ignoredOptionalDependencies` names it;
  - `excludeLinksFromLockfile` is `true` and it is a `link:` dependency, a path to a folder, or a `file:` path to a workspace package.
- Sometimes the lock cannot tell dx whether pnpm left a package out on purpose. The run does not fail, `--prune` keeps the package, and dx prints it as `not checked:`. This happens when:
  - you have a pnpmfile with hooks, because a hook can remove packages;
  - an optional package matches both a pattern and a `!` pattern in `ignoredOptionalDependencies`, because the lock does not keep their order;
  - `excludeLinksFromLockfile` is `true` and the package has the name of a workspace package, because pnpm may have linked it.

  ```text
  not checked: npm: left-pad (declared in web/package.json:12): the lock has no entry for it, maybe because a pnpmfile hook removes it
  ```

- When a target may use such a package, dx cannot see which peers it needs. dx then prints the idle packages it could need as `not checked:` too, and `--prune` keeps them:

  ```text
  not checked: npm: react (declared in web/package.json:11): react-dom (declared in web/package.json) may need it, but the lock has no entry for react-dom, maybe because a pnpmfile hook removes it
  ```

- When Bazel cannot read your BUILD files, the run fails with `cannot read the build graph` and Bazel's error. It still lists the outdated packages and failed lookups it found, and JSON emits an `update_failed` error.

Missing dependencies:

- A package is missing when a target uses its label and the lock file holds it, but no manifest of the set declares it: ``missing: <set>: <name> (used by <label>); add it with `dx add` or to the manifest by hand``, with the first such target. Workspace members and packages that a member declares are not listed.
- When several sets share a hub, the set with the manifest nearest to the target lists the package.
- An import that no `deps` entry covers is not listed here. `dx generate` reports it.
- JSON emits an `update_missing` warning per missing entry.

For both:

- The run exits `1` when any unused or missing entry is listed, unless `--fail-on=error`.
- Fix unused entries with `dx update --apply --prune`. [Prune](#prune) says what it can edit.
- Declare a missing package with [`dx add`](add.md), or write it in the manifest by hand.

### Exit codes of `--outdated`

`--offline` fails with `offline_required`.

| Code | Meaning                                                                                                                                                                                                         |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Lookups finished, also with outdated packages.                                                                                                                                                                  |
| `1`  | A lookup failed, for example because a registry answered with an error, `--offline`, Bazel could not read the BUILD files, dx could not parse a manifest or lock, or an unused or missing entry at `--fail-on`. |
| `2`  | Usage or scope error, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load.                                                                                                   |
| `36` | dx could not read a manifest or lock file, found Bazel but could not start it, or could not reach a registry.                                                                                                   |

## Pull requests

```sh
dx update --pr
dx update --pr --automerge=none --max-prs=2
```

`--pr` needs `git`, a GitHub token, a clean working tree and a checked-out branch. That branch is the pull request base. The token comes from `GH_TOKEN`, else `GITHUB_TOKEN`, else `gh auth token`. dx talks to GitHub through its API, at `GITHUB_API_URL` when set, and reads the repository from `GITHUB_REPOSITORY` or the `origin` remote. It covers the same sets as `--outdated`, including GitHub Actions pins and `.bazelversion`. Bazel modules are the exception: name them, as in `dx update --pr bazel` or `dx update --pr bazel:rules_php`. A set that dx cannot edit, such as `terraform`, gets no pull request: its packages print as skipped with `dx cannot edit this set`.

Each dependency set gets one pull request on `dx-update/<set>`, such as `dx-update/github-actions`. Characters other than letters, digits, `.`, `_` and `-` become `-` in branch names.

A `<set>:<package>` selector gives each picked package its own pull request on `dx-update/<set>--<package>`, such as `dx-update/bazel--rules_php`. A run over the whole set leaves out a package while its own pull request is open, and never closes that pull request:

```bash
dx update --pr --allow-major --automerge=none bazel:rules_php
```

The sets run one after another. Each day another set goes first, so a set that fails every day cannot keep the others from their turn. The rest follow by how long they have waited: dx compares the last commit on `origin/dx-update/<set>` and the last merged `Update <set> dependencies` commit, and a set with neither goes before the others.

For each set, dx:

1. Resets the branch to the base commit.
2. Drops released patches in a workspace with `patches/upstream.py`, as in rules_dx itself. See [Patches](#patches).
3. Widens each package, which also refreshes the lock of its set. One that fails is undone and left out. dx never updates the whole set here, so a version that `--min-age` skipped is not picked up that way. When a Bazel module or a container image moved and the workspace has a `MODULE.bazel.lock`, dx refreshes that too.
4. Runs `dx check`, which also runs the tests. When the check or the lock refresh fails and the set updates several packages, dx looks for the packages that break it by checking the updates in halves, and leaves those out.
5. Commits. If `origin` has the same files on the same base and a pull request is open, it does not push. It edits the title and body when they differ and prints `updated the text of #<n>`, or else `unchanged #<n>`.
6. Pushes with `--force-with-lease`. If the base moved or a newer version appeared, it rebuilds and pushes again.
7. Edits the open pull request or creates one.
8. Sets auto-merge by `--automerge`.

After the first failed check, dx also runs `dx check` once on the base commit. When that fails too, the error says `the check fails without the updates`, and dx tries only the sets that fix an advisory or drop a patch.

A set in which no file changes prints `nothing to change`.

A left-out package prints `<set>:<package> <old> -> <new> was not applied: <reason>` or `... failed the check: <reason>`, the body lists it, and the exit code is `1`. The rest of the set is still published.

A set in which every package fails is reset and not pushed; the next set runs. The base branch is checked out again at the end.

### Auto-merge

- It turns on auto-merge with the squash method. The repository must allow auto-merge, or the line ends with `auto-merge not enabled: ...` and the exit code is unchanged.
- The base branch must require a status check or a workflow, in branch protection or in a ruleset. When it requires none, or GitHub does not say, auto-merge is off, the line ends with `auto-merge left off: ...` and the exit code is unchanged.
- It also sets auto-merge on an `unchanged` pull request, so one that was opened before the check was required gets it on the next run.
- For a `0.x` version, a minor bump counts as major.
- An update that holds a prerelease is never merged automatically.
- A refresh that raises a pull request above the level turns auto-merge off.
- When dx cannot turn auto-merge off on an open pull request, the pull request can still merge by itself. Its line is an error that says so and why, and the exit code is `1`, or `36` for a network failure.
- A version with no publish date is kept, and the body says `age unknown`. For `pins` it is a failed lookup instead.
- A `pins` update is merged like any other package. The body says where the digest of each download comes from, and names each quality tool whose checksum comes from another source than before. An update fails when the pinned download has a published checksum and the new one has none.

### Pull request text

The body lists each package as `old -> new` with:

- its registry link, except for container images;
- compare and release links when the registry names a GitHub repository (cargo and ruby read it from the crates.io and rubygems.org metadata). Tag names come from `git ls-remote --tags`, in one of the forms `<version>`, `v<version>`, `<package>@<version>`, `<package>-v<version>` and `<package>-<version>`. With no match, the body links the releases page only. A failed metadata fetch leaves only the registry link;
- a `prerelease` mark;
- the changed lock files with line counts.

A lock tool can also move, add or remove another package that an update needs. The body lists each one under `The lock tool also moved`, and `--automerge` counts it: a new package or a new prerelease needs `all`. `--min-age` does not check the age of these packages.

When dx cannot read a changed lock file, the body says so, and only `--automerge=all` merges it.

### Skipped updates

- A skipped package prints `skipped <set>:<package> <old> -> <new>: <reason>` with `major` or `too new`. JSON emits an `update_pr_skipped` notice.
- A version is never `too new` when it drops a [patch](#patches), or when it fixes an advisory that affects the current version. dx reads the advisories that `dx security` uses.
- A set over `--max-prs` prints `skipped: --max-prs=<n> reached`.
- A push refused for workflow files prints `skipped: token cannot push workflow files`.
- Skips do not change the exit code.
- If the token may not create pull requests, the run fails and names the setting "Allow GitHub Actions to create and approve pull requests".

### Export

`dx check` runs the code of the new versions, so a CI job that can write to the repository should not run it. With `--export=<dir>`, dx applies, checks and commits each set as above, then writes files instead of pushing. The token only needs to read. A later job, with a token that can write and without running the new code, can publish them:

```bash
dx update --pr --export=/tmp/updates
```

- `<dir>/<branch>/changes.patch` is the update as a patch on the base commit, for `git apply --index`.
- `<dir>/<branch>/update.json` holds the `title` and `body` of the pull request, and `merge`: whether `--automerge` allows its merge. dx turns on no auto-merge.
- For a pull request with no updates left, `update.json` only holds `close`, the comment to close it with.

`<dir>` must be an absolute path outside the workspace. Each set prints `exported to <dir>/<branch>`. A set that fails writes no `update.json`. dx writes `update.json` last, so a folder without one is not a whole update: ignore it. When the run is stopped, the sets that finished keep their files.

### Stale pull requests

Before the sets, dx closes open `dx-update/<set>` pull requests on the base branch that have no updates left. It only closes those of whole sets this run covers, and keeps one when a lookup failed or its updates were skipped. It deletes the branch, comments `dx update: no updates left for this group.` and prints `closed #<n>`. Pull requests from forks are left alone.

### Exit codes of `--pr`

| Code | Meaning                                                                                                                                                     |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Every set published, unchanged or closed, or nothing outdated.                                                                                              |
| `1`  | A set, a package, a check, a test, a close or a lookup failed, or dx could not parse a manifest or lock.                                                    |
| `2`  | Usage or scope error, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load.                                               |
| `36` | dx could not read or write a file, found Bazel but could not start it, could not start `git`, could not download the advisories, or could not reach GitHub. |

### Generated files

In a rules_dx checkout, each pull request that bumps a Bazel module runs `//core/modules:update_all` before `dx check`. That target runs every `write_source_files` target of the checkout, such as the ones for the digests of the Python bytecode and for the Python download index in `patches/rules_py/pinned_pbs_index.patch`, which dx copies from `MODULE.bazel.lock`. It leaves out the Erlang module list on a platform without Erlang. To add a target, list it in `additional_update_targets`. When its output depends on modules or pins, list the output in `tools/ci/maintenance/update_paths.sh` too. A `pins` update runs it too. After a pin you change by hand, such as `release` in `python/pins.json`, run `dx generate --apply`. It runs the `generate_targets` of `MODULE.bazel`: first `//core/modules:update_lang_projections`, because the other targets load what it writes, then `//core/modules:update_all`.

### Patches

In a workspace with `patches/upstream.py`, dx reads the `Upstream:` line of each patch that a `single_version_override` applies to a module it bumps. It runs `//patches:upstream` to look the fixes up. When every fix the line names is merged in the BCR, or is in a release at or below the new version, dx:

- deletes the patch file;
- removes its label from the override's `patches` list, and drops `patches` and `patch_strip` when the list is empty.

When `//patches:upstream` fails or dx does not find Bazel, dx keeps every patch, reports a failed lookup and exits `1`. When dx cannot start Bazel for another reason, such as file permissions, it does the same and exits `36`.

## Widen or add one package

```sh
dx update --apply crates:anyhow 1.0.100
dx update --apply go:github.com/google/go-cmp 0.7.0
dx update --apply bazel:rules_cc 0.3.0
dx update --apply web:vue 3.5.42
```

One `set:package` and one version move that requirement to the new version, which dx calls widening. To declare a new package, use [`dx add`](add.md). A version starts with a digit, or with `v` and a digit, or is a commit SHA. For `containers` it is a digest: `sha256:` and 64 hex digits. The set is a [dependency set](dependency-sets.md) or a built-in: `bazel`, `containers`, `github-actions` or `pins`. An unknown set exits `2` and lists the valid names. `ansible`, `apt`, `bicep`, `dub`, `fpm`, `luarocks`, `terraform` and `zig` sets cannot do this: they fail with `update_widen_failed` and exit `1`.

- Without `--apply`, it exits `0` when the manifest already declares the version, and `1` with an `update_widen_failed` error that says `update drift`.
- A version already declared reports `update_no_change`, writes nothing and exits `0`, also under `--offline`. Under `--offline`, `pins` and a `github-actions` tag fail with `offline_required` even then. `pins` with `--apply` also runs its refresh again, so it finishes an update that was stopped. For a quality tool, a run without `--apply` reports `update drift` while `lock.json` holds another version.

| Set              | Edit                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `bazel`          | The `bazel_dep` version and the `version` of its `single_version_override`, keeping patches and the `# floor:` lines.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `containers`     | The `digest` of the `oci.pull` with that name in `MODULE.bazel`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `github-actions` | A tag resolves to its commit SHA through `api.github.com` (`GH_TOKEN` or `GITHUB_TOKEN` when set). The SHA is written at every use of the action, in all jobs and workflows; a `# v4` comment becomes the tag. A step reused through a YAML anchor is edited once, at the anchor. A workflow that reaches the action through an alias of its `uses:` value, a merge key, or a `uses:` anchored outside a job or step is refused. `--offline` fails a tag with `offline_required`; pass a SHA.                                                                                                                                                                                                                            |
| `pins`           | A `pins.json` that a top-level `<dir>/lang.json` lists: version, URLs, `strip_prefix` and sha256 of every cell. `pins:<path>#<archive>` moves only that `archives` entry. In a file with a `suite`, the version is a snapshot such as `20261221T191031Z`, and every package moves to its file and sha256 in that snapshot. `pins:core/quality/artifacts/pins.json#<tool>` moves one quality tool, then runs `bazel run //core/quality/artifacts:update -- --tool <tool>`, which downloads the tool for every platform and writes `lock.json`. Each download is compared with the publisher's checksum, or else with the SHA-256 that GitHub, or the integrity that npm, lists for the file; a mismatch fails the update. |
| `cabal`          | Bound in `build-depends`, then moves that package, as far as the locked versions of the others allow. When they do not allow it, run `dx update --apply <set>` to move the whole set.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `cargo`          | Crate in every manifest that declares it, keeping the operator, then `cargo update --workspace`, which keeps the locked version of every other crate that still fits.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `composer`       | Constraint in `require` or `require-dev` of `composer.json`, keeping the operator, then `composer update <package> --with-all-dependencies --no-install` and the digest refresh.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `cpan`           | Version on the module's `requires` line of `cpanfile`, keeping the operator, then `carton install`, `carton update <Module>` and the cpan lock step. Versions are decimal (`2.06`, `1.002_003`) or dotted (`v1.0.35`, `1.1.2`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `go`             | `require` line of `go.mod`, then regenerates `go.sum`. If a module needs a newer Go, the `go` line rises too. If go fails or would change anything else in `go.mod`, the widen stays, `go.sum` is untouched, and the report names `dx update --apply <set>`, and `go mod tidy` for a `go.mod` that is out of date.                                                                                                                                                                                                                                                                                                                                                                                                       |
| `hex`            | Requirement of the `{:name, "<op> x.y.z"}` tuple in `mix.exs`, keeping the operator, then `mix deps.update <package>` with the pinned mix.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `julia`          | `[compat]` entry in `Project.toml`. See [julia](dependency-sets.md#julia).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `maven`          | Version of the entry in `gradle/libs.versions.toml`, then the maven lock step. Use `<set>:<group>:<artifact> <version>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `npm`, `uv`      | `package.json` or `pyproject.toml`, then refreshes the lock. In an `npm` set with members, every `package.json` that declares the package. A `catalog:` or `workspace:` entry stays as it is. An npm version with `^`, `~` or `=` becomes the exact version. A `uv` requirement keeps its operator, and one without a version becomes `>=`.                                                                                                                                                                                                                                                                                                                                                                              |
| `nuget`          | `Version` of the `PackageVersion` entry in `Directory.Packages.props`, keeping the brackets of an exact version such as `[1.2.3]`, then the nuget lock step.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `opam`           | Constraint in `depends:` of the `.opam` file. See [opam](dependency-sets.md#opam).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `pub`            | Constraint in `dependencies` or `dev_dependencies` of `pubspec.yaml`, then the pub lock step with the package upgraded. A `>=a <b` range gets the new lower bound, and an upper bound that excludes the new version moves to the next breaking version. See [pub](dependency-sets.md#pub).                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `ruby`           | Literal requirement on the gem's Gemfile line, then the ruby lock step with the gem upgraded.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `swiftpm`        | `from:` or `exact:` version in `Package.swift`, then `swift package update <package>`. See [swiftpm](dependency-sets.md#swiftpm).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

A package that is not declared, or whose constraint is not one literal version, is refused. For example, dx refuses `>=2,<3`, `<3`, `>1`, `1.2.*`, an `npm:` alias and a Git address, and names the line. Change those by hand. A pub `>=1.0.0 <2.0.0` range is the exception: see the `pub` row.

After the edit, dx refreshes the lock:

- Most dependency sets run the lock tool of the set. When the refresh fails, dx keeps the edit, puts the set's locks back, reports `update_failed` with the command to run next, and exits `1`. If dx finds the tool but cannot start it, it exits `36`.
- A set whose lock is a `MODULE.bazel.lock` refreshes it with `bazel mod deps --lockfile_mode=update`. When an extension then locks an entry other than `general`, so the lock would differ per host, the run names the extension, keeps the widen, puts the lock back and exits `1`.
- For a `bazel_dep`, dx asks Bazel which version it uses. If your other dependencies need a newer one than you named, dx puts your files back, names that version and exits `1`. With `--offline`, dx skips this check.
- `bazel`, `containers` and `github-actions` refresh nothing, and `pins` refreshes only what the table names and, in a rules_dx checkout, the [generated files](#generated-files). Review the diff and run `bazel build //...`. When the `pins` refresh fails, dx puts `pins.json`, `lock.json` and the generated pins data back, reports `update_widen_failed` and exits `1`, or `36` if it finds Bazel but cannot start it.
- With `--apply`, a pending widen fails with `offline_required` under `--offline` before dx writes anything, when the refresh needs the network.

Duplicate declarations, a missing or computed version or name, and a `MODULE.bazel` dx cannot parse fail without writing. Without a version or `--pr`, `dx update` never touches a `bazel_dep` or its override.

JSON emits `command_started`, then one `add_declared` notice for an insert or one `update_widened` notice for a widen. Its `path` names every manifest dx wrote. After a lock refresh comes an `update_set_success` notice, or an `update_failed` error when the refresh fails. `command_finished` is last.

### Exit codes for one package

| Code | Meaning                                                                                                                       |
| ---- | ----------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                                      |
| `1`  | A pending widen without `--apply`, or an operational failure.                                                                 |
| `2`  | Usage or scope error, an unknown set, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load. |
| `36` | dx could not read or write a file, found a tool but could not start it, or could not reach a registry.                        |

## Tool Resolution

```sh
dx tool_resolve --label @rules_dx//core/quality/artifacts:gitleaks --var DX_GITLEAKS_BIN --print
```

Use `dx tool_resolve` to get the path of a tool that rules_dx pins, for example to set `DX_UV_BIN`. It asks Bazel where the tool is, builds the label so the file is on disk, and writes the absolute path to a variable.

| Flag                | What it does                                                                                             |
| ------------------- | -------------------------------------------------------------------------------------------------------- |
| `--label <label>`   | Pinned tool label. Required.                                                                             |
| `--var <name>`      | Variable that receives the path. Required.                                                               |
| `--bazel <path>`    | Bazel binary. Default `bazel`.                                                                           |
| `--workspace <dir>` | Directory for the inner Bazel commands. Default `BUILD_WORKSPACE_DIRECTORY`, else the current directory. |
| `--env-file <path>` | File that receives `VAR=path`. Default `GITHUB_ENV`.                                                     |
| `--print`           | Prints `VAR=path` instead of writing a file.                                                             |
| `-- <args>`         | Passed to the inner `bazel cquery` and `bazel build`.                                                    |

A failure prints `tool_resolve_failed: <reason>` and exports nothing. It exits `0` on success, `1` on a failure, and `2` when it cannot read the flags.
