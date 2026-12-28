# `dx security` and `dx license`

Use `dx security` to find leaked secrets and dependencies with known vulnerabilities, and `dx license` to find dependencies whose license you don't allow.

```sh
dx security
dx license
```

Each finding is one line that names the file, the package and the rule. To fix a vulnerable dependency, move it to a fixed version with [`dx update`](update.md). To allow a finding you have reviewed, [accept it](#accept-a-finding) with a reason and an end date. `dx license` usually fails in a new project: see [the first run](#the-first-run-fails).

Both commands read your [dependency sets](dependency-sets.md). A dependency set is one lock file plus the manifests it locks, such as `Cargo.lock` and `Cargo.toml`. Neither command changes files in your repo, except with `--accept`. `dx security` downloads advisory data to `.cache/dx/advisory`.

Each set also has a `<set>.security` and a `<set>.license` target, such as `crates.security`. `bazel run //:crates.security` runs `dx security crates`. `bazel build` and `bazel test` do not run them. `dx generate --apply` writes the targets.

More examples:

```sh
dx security --offline --fail-on warning
dx security --report sarif=security.sarif //apps/web/...
dx license --fail-on error //...
dx license --report spdx=sbom.spdx.json --report cyclonedx=sbom.cdx.json
```

## Usage

```text
dx security [--here] [--offline] [--fail-on info|warning|error] [--report sarif=<dest>] [--accept <advisory>[:<package>]|package:<set>:<package>:<source>[:<revision>] --reason <text> --expires <YYYY-MM-DD>] [scope...] [-- bazel-options...]
dx security --verify <file> --repo <owner/name> [--bundle <file>.sigstore.json]
dx license  [--here] [--offline] [--fail-on info|warning|error] [--report sarif|spdx|cyclonedx=<dest>] [--accept <package> --reason <text> --expires <YYYY-MM-DD>] [scope...]
```

## Flags

| Flag                                                                                   | What it does                                                                                                                                            |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                                                                                       |
| `--offline`                                                                            | Runs without network. `dx security` uses the [advisory data](#advisory-data) on disk and fails when there is none. `dx license` needs no advisory data. |
| `--fail-on info\|warning\|error`                                                       | Fails on findings at this severity or above. Default `warning`. Not with `--accept` or `--verify`.                                                      |
| `--report sarif=<dest>`                                                                | Writes SARIF, the static analysis results format code hosts read. Repeatable. `-` is stdout. No report goes with `--accept` or `--verify`.              |
| `--report spdx=<dest>`                                                                 | `dx license` only. Writes an SPDX 2.3 JSON SBOM (software bill of materials) of the scoped dependencies and their licenses.                             |
| `--report cyclonedx=<dest>`                                                            | `dx license` only. Writes a CycloneDX 1.6 JSON SBOM of the scoped dependencies with purl, version and license.                                          |
| `--accept <finding>`                                                                   | Adds an exception for a finding instead of reporting it. Needs `--reason` and `--expires`. Repeatable. See [Accept a finding](#accept-a-finding).       |
| `--reason <text>`                                                                      | Why the accepted finding is allowed. Needs `--accept`.                                                                                                  |
| `--expires <YYYY-MM-DD>`                                                               | When the exception must be reviewed again. Needs `--accept`.                                                                                            |
| `--verify <file>`                                                                      | `dx security` only. Checks a downloaded asset against its Sigstore bundle. Needs `--repo`.                                                              |
| `--repo <owner/name>`                                                                  | The GitHub repository that must have signed the asset. Needs `--verify`.                                                                                |
| `--bundle <file>`                                                                      | The Sigstore bundle. Default `<file>.sigstore.json`. Needs `--verify`.                                                                                  |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                                                                  |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                                                                                 |

`dx security` passes options after `--` to the [container image](#container-images) build. `dx license` takes none and exits `2` with them.

## Scopes

A scope is a dependency set name, a lock file, a file, a folder or a target. A target is something Bazel can build, named by a label such as `//apps/web:server`. `//...` means every package in the workspace. With no scope, both commands run `//...`. See [Scope Defaults](scope-defaults.md).

```sh
dx security //apps/web:server   # the lock files this target uses
dx security apps/web            # the lock files the targets in this folder use
dx security npm                 # one dependency set
```

| Scope                                                                                    | Lock files dx checks                                    |
| ---------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| None, `//...` or `MODULE.bazel`                                                          | Every dependency set                                    |
| `MODULE.bazel.lock`                                                                      | None. dx checks the [Bazel modules](#bazel-modules)     |
| A dependency set name, such as `npm`                                                     | That set                                                |
| A lock file or manifest of a set, such as `apps/rs/Cargo.lock` or `//apps/rs:Cargo.lock` | The set that owns the file                              |
| A target, such as `//apps/web:server`                                                    | The sets the target uses, wherever their lock files are |
| Any other file, such as `apps/web/server.ts`                                             | The sets used by the targets that own the file          |
| A folder, such as `apps/web` or `//apps/web/...`                                         | The sets used by the targets in the folder              |

- dx follows everything a target depends on, including targets in external repositories, and names one target that uses each lock file.
- dx reads each selected lock file whole.
- Both commands check whole sets. `npm:react` exits `2`.
- `dx security` scans container images only in the targets and folders you pass, or in the whole workspace with `//...`. A set name or lock file scans no images.
- If a target or folder you pass uses no lock file, dx names it as [not checked](#package-lists) and exits `0`.
- If the lock file or manifest of a dependency set is in the folder you pass but none of the folder's targets use the set, dx names the set as [not checked](#package-lists). Add the set name as a scope to check it.
- A folder with [`# dx:exclude`](config.md#leave-out-a-folder) is checked when you pass it, or a file or target in it. When you pass a folder above it, dx still checks the dependency sets whose files are in it, and names the folder as not checked, because its targets can use other sets.
- dx does not look at the toolchains Bazel picks for a target. To check a lock file that only a toolchain uses, pass its set name or run `//...`.
- dx reads the targets from BUILD files and downloads nothing. If one of your packages needs a download first, the command fails, names the repositories and gives the `dx fetch` command to run. If Bazel cannot load the packages for another reason, the command fails too. When you pass a file that is not a lock file or manifest of a set, every package must load, because a target in any package can use it. Folders with [`# dx:exclude`](config.md#leave-out-a-folder) are the exception: dx names one that does not load as not checked.
- If a scope matches no target, the command exits `2`. If another scope in the same command matches, dx names the empty one as not checked.
- If your targets use a lock extension such as `maven` only through another module, dx names its repositories as not checked: they belong to no dependency set in your `MODULE.bazel`.
- If your targets use a package that `MODULE.bazel` pins beside a lock file, dx names it as not checked. Examples are a `go_deps.module` that your `go.mod` does not list, and an `npm.npm_import`.
- dx checks Go modules at the versions Bazel builds, so it covers a version that another Bazel module raises above your `go.mod`. It names two cases as not checked: a Go module that Bazel takes from a Bazel module instead, and a set whose raised versions dx cannot see because `MODULE.bazel` has no `use_repo` for it.
- dx names an external repository that Bazel has not downloaded as not checked. Many of these are for another platform.
- With no dependency set in `MODULE.bazel`, a run passes only if `MODULE.bazel` uses none of the [package lists](#package-lists) below without a set. If dx finds one, both commands exit `2` and name it. `dx security` still scans for secrets.

## Package lists

Both commands also look at the package lists that belong to no dependency set. The scope does not change this search. A package list is one of these:

- A lock file of an ecosystem in [Dependency Sets](dependency-sets.md), `.terraform.lock.hcl`, `poetry.lock`, `Pipfile.lock`, `pdm.lock`, `package-lock.json`, `yarn.lock`, `bun.lock`, `bun.lockb`, `npm-shrinkwrap.json`, `gradle.lockfile`, `rebar.lock` or `stack.yaml.lock`.
- A manifest of an ecosystem in [Dependency Sets](dependency-sets.md), `requirements*.txt`, `*.cabal` or `vcpkg.json`, if it declares an external dependency or dx cannot parse it. Packages that ship with GHC, such as `base` and `text`, do not count.

`MODULE.bazel` uses a file when it, or a file it includes, names the file with a label such as `//app:requirements.txt`. A plain path from the workspace root, such as `requirements.txt`, counts too, but only if the file exists. dx does not report a plain path to a missing file. Write `//:requirements.txt` to get an error when the file is missing. What dx does depends on that:

| Package list                                  | Result                                       |
| --------------------------------------------- | -------------------------------------------- |
| Used, and its ecosystem has advisories        | Finding `unowned-lock` or `unowned-manifest` |
| Used, but the file is missing                 | The run fails                                |
| Used, any other ecosystem without advisories  | Named as not checked                         |
| Not used by `MODULE.bazel`                    | Named as not checked                         |
| A Maven, Cargo or npm hub without a lock file | Finding `unlocked-hub`                       |

- A finding has the tool and rule prefix `vuln` in `dx security`, where it is a warning, and `license` in `dx license`, where it is an error. Give the file a dependency set, or set the attribute that the message names on the hub. You cannot accept these findings.
- A run that names something as not checked still passes, but it does not say `clean`, and `--quiet` still prints that line on stderr:

  ```text
  audit security: no findings; not checked: dub, 2 packages; not used by MODULE.bazel: tools/Cargo.lock (cargo), e2e (its own module, run dx there)
  ```

- If one of these files belongs to npm, the message ends with the steps that let dx check the first one. Run the `pnpm` command first, then `dx generate --apply`, which adds the set to `MODULE.bazel`:

  ```text
  audit security: no findings; not checked: not used by MODULE.bazel: web/package-lock.json (npm); to check web/package-lock.json, run `pnpm import` in web, then run `dx generate --apply`
  ```

- If `dx generate --apply` does not add a set for that folder, such as a folder it leaves out or a `package.json` without dependencies, the message tells you to [add the set yourself](dependency-sets.md#npm).
- dx checks npm packages only through `pnpm-lock.yaml`. It does not check a `package-lock.json`, `npm-shrinkwrap.json`, `yarn.lock`, `bun.lock` or `bun.lockb`, but names it. If a dependency set already covers that folder, the message names the `pnpm-lock.yaml` that dx checks instead.
- Text names five files that `MODULE.bazel` does not use, lock files first. It shortens other long lists the same way. `-v` and JSON name all of them. A SARIF report holds the full text as a note.
- A nested Bazel module is a directory with its own `MODULE.bazel`, `REPO.bazel`, `WORKSPACE` or `WORKSPACE.bazel`. Its unused files count as one entry. Run dx in that directory to check them.
- A manifest that belongs to the workspace of an audited lock is not named, such as a pnpm, uv, Cargo, Dart or Julia workspace member, an app of an Elixir umbrella or a package of `cabal.project`.
- dx names a file and the links to it once. When a dependency set uses one of them, dx names none of them.
- The search skips git-ignored files, `node_modules` and folders with [`# dx:exclude`](config.md#leave-out-a-folder), unless `MODULE.bazel` uses the file. A dependency set in such a folder is audited too.
- The search does not know `pom.xml`, `build.gradle`, `.csproj`, `Pipfile`, `Chart.yaml` or `*.tf` files, so it does not name them.

## Output

Text prints one line per finding, then a summary. `--quiet` hides the summary, unless dx did not check something. A failed run also prints `dx: <code>: <message>` on stderr.

```text
<path>: <severity>: <message> [<rule>]
```

When a report goes to stdout, the lines go to stderr. The summary goes there too, but only if dx did not check something.

JSON emits `command_started`, the events below and `command_finished`. Each finding is one `diagnostic` event with `tool`, `rule`, `path`, `severity` and `message`.

- Vulnerability: tool `vuln`, rule `vuln/<advisory>`, `package` with `name`, `version` and `fixed`.
- Image vulnerability: tool `trivy`, rule `trivy/<advisory>`.
- License: tool `license`, rule `license/<license>`, `package` with `name`, `version` and `license`.
- Secret: tool `gitleaks`, the rule is the Gitleaks rule id, for example `aws-access-token`.
- An accepted finding emits an `audit_accepted` notice, and each report a `report` event.
- A clean run emits a `notice`: `audit_security_clean` or `audit_license_clean`. When dx did not check something, the notice is `audit_not_checked`, and its message [names it](#package-lists).
- A failed run emits an `error`. The usual code is `audit_failed`, for example for a finding. [Advisory Data](#advisory-data) names the codes for missing advisory data.

## Reports

`dx security` writes `sarif`. `dx license` writes `sarif`, `spdx` and `cyclonedx`.

- A relative destination is relative to the workspace root. Parent directories must exist.
- Two reports with the same destination fail before anything runs.
- A failed write keeps the previous file. dx still prints the result of the audit and exits `1`.
- SPDX and CycloneDX reports are sorted and dated from `SOURCE_DATE_EPOCH` or `DX_AUDIT_TODAY`, so reruns match byte for byte. Pass both to get them from one audit.

## Exit codes

Both commands share these.

| Code | Meaning                                                                                                                                                                                                                                                                                                                                                                                     |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                                                                                                                                                                                                                                                                                                    |
| `1`  | A finding at or above `--fail-on`, an unassessed package or missing advisory data in `dx security`, a [package list](#package-lists) that `MODULE.bazel` uses and dx cannot check, an expired or unmatched entry in `security.toml` or `license.toml`, a `security.toml`, `license.toml` or `Cargo.toml` that dx cannot read or parse, a failed `--verify`, or another operational failure. |
| `2`  | Usage error, a scope that matches no target, a file that no target owns, a scope whose packages Bazel cannot load, a workspace with [no dependency set](#scopes) and a package list or hub that needs one, an `--accept` that matches no finding, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load.                                                   |
| `36` | dx could not read `MODULE.bazel` or a directory it searches for lock files, or `--accept` could not read or write `security.toml` or `license.toml`, for example because of file permissions.                                                                                                                                                                                               |

## Vulnerabilities

`dx security` matches each set's lock file against the current advisories of its family, such as `npm` or `cargo`. An advisory is a published report of a problem in some versions of a package. dx downloads them: see [Advisory Data](#advisory-data).

- Families with advisory data: `cargo`, `go`, `maven`, `npm`, `nuget`, `pypi` for `uv` sets, `rubygems` for `ruby` sets, and the families that the sections of [Dependency Sets](dependency-sets.md) name. The `npm-*` sets share the `npm` advisories.
- `ansible`, `bicep`, `dub`, `fpm`, `luarocks` and `powershell` have no advisory data. The run passes without a finding, but it is not `clean`. It names each such ecosystem and the number of locked packages:

  ```text
  audit security: no findings; not checked: dub, 2 packages; luarocks, 1 package
  ```

- The run fails when the lock of such a set is stale, which means that a manifest changed or was added after dx wrote the lock. Run `dx generate --apply`.
- A version dx cannot parse marks the package unassessed, and the run exits `1`.
- The run fails when the lock file that holds a set's versions is missing, unreadable or has merge conflict markers.
- An `npm` set reads `pnpm-lock.yaml` (`lockfileVersion` 9.0). Each finding names its lock file.
- Advisories cover only registry releases. A package from Git, a branch, a URL, a local archive, a private registry or a directory outside the workspace is unassessed, and the run exits `1`. The message names the package and its source. See [Packages outside a registry](#packages-outside-a-registry). A directory inside the workspace is skipped. dx follows links first, so a link to a folder outside the workspace counts as outside. A folder that dx cannot resolve fails the run.
- A package list that `MODULE.bazel` uses without a set, and a hub without a lock file, are findings too. See [Package lists](#package-lists).
- Each advisory has a kind: `vulnerability`, `unsound`, `unmaintained`, `notice` or `yanked`. Only kinds in `fail_on` of `security.toml` fail the run. By default every kind fails.
- Critical, high and unscored advisories are errors, medium and moderate ones are warnings and low ones are info. `--fail-on` decides which fail the run.

### Bazel modules

`dx security` and `dx license` also check the modules in `MODULE.bazel.lock`, which is where C and C++ dependencies such as `zlib` and `curl` come from. They do so with no scope, `//...`, `MODULE.bazel` or `MODULE.bazel.lock`. You need no dependency set.

When `MODULE.bazel` declares a `bazel_dep` but there is no `MODULE.bazel.lock`, or the lock lists no registry files, the run names Bazel modules as not checked and is not `clean`. Run `dx lock --apply` to make the lock.

```text
MODULE.bazel.lock: warning: curl@8.8.0.bcr.3 vulnerable to CVE-2024-6197 (severity Medium; fixed in 8.9.0) [vuln/CVE-2024-6197]
```

- dx reads where each module's source comes from, then asks [OSV](https://osv.dev), a public vulnerability database, about that tag or commit. `zig` packages are checked the same way.
- dx asks only about the sources your project uses.
- A module dx cannot match is named as not checked, with the reason. Examples are a source repository without advisories, advisories that list no version tags and a module cut from a larger repository. A run like that is not `clean`.
- A module that patches its source can still be reported after a patch fixed the problem. The message names those modules. Check the patch, then [accept](#accept-a-finding) the finding:

```sh
dx security --accept CVE-2024-6197:curl --reason "Fixed by our patch." --expires 2027-03-01
```

`dx license` reads the license of each module:

- from the `LICENSE` or `COPYING` files in the module's source, when their text matches a known license;
- from the license that the module declares in its `BUILD` files.

Some projects have more than one license:

- A choice, such as `MIT` or `GPL`, is read as `MIT OR GPL-2.0-only`, so one allowed license is enough. The project must state the choice with `OR`: as two links in a license file or the `README`, or as an `SPDX-License-Identifier: A OR B` line.
- Several license files without a stated choice are read as `A AND B`, so each one must be allowed.

A module is `UNKNOWN` when the answer is not clear: it has no license file, or a text was changed beyond the names and years. dx never guesses. A `GPL`, `LGPL` or `AGPL` text outside a choice also stays `UNKNOWN` unless the module declares the license, because the text does not say which later versions apply.

dx checks every module in the lock file, also rule sets and modules that only tests use, as it does for development dependencies of other languages. When dx cannot read a module's source, the run names the module.

For an `UNKNOWN` module, look up the license. Then [accept](#accept-a-finding) the finding, or add an [`[[inventory]]`](#licensetoml) entry. An entry also overrides what dx reads:

```toml
[[inventory]]
package = "zstd"
family = "bazel"
license = "BSD-3-Clause"
versions = "1.5.7.bcr.3"
text_present = true
```

Both commands name the root module extensions whose repos `MODULE.bazel.lock` does not list, because dx can't check those repos.

### Packages outside a registry

An unassessed package looks like this:

```text
audit security: incomplete assessment: http in app comes from the Git repository https://github.com/dart-lang/http.git at 4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e
```

For a host that is not a known public one, the message shows the scheme, the host and a hash of the path, never the path itself. If the URL has a query and no commit or content hash pins the package, the address of any host ends in a hash that also covers the query. dx never prints the query, the user or the password.

To fix it, do one of these:

- Use a release of the package from the public registry.
- Review the package, then accept it until a date you choose. The message ends with the command to copy:

```sh
dx security --accept 'package:app:http:https://github.com/dart-lang/http.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e' --reason "Reviewed at the pinned commit." --expires 2027-03-01
```

This adds an [`[[exception]]`](#securitytoml) with the `set`, the `package`, its `source` and its `revision`. The entry accepts only that package from that source at that revision. After an update to another revision or source, review and accept it again. A new user or password keeps the entry valid. So does a new query, if a commit or a content hash pins the package. A new token inside the path, or in the query of a package that nothing pins, needs a new entry. dx offers no command for an address that it cannot read: fix the address in the lock file. It does not accept an advisory or a version that dx cannot parse. Remove an entry that matches no package any more, or the run fails.

### Registry mirrors

dx reads the registry of each package from the lock files of `cargo`, `composer`, `hex`, `julia`, `maven`, `npm`, `nuget`, `pub`, `ruby` and `uv` sets.

- A package from any other registry than the public one, such as crates.io or PyPI, is unassessed.
- A package that can come from the public registry and a private one is checked against the advisories and is also unassessed.
- A package whose registry the lock file does not name is unassessed. A mirror does not cover it.
- `pnpm-lock.yaml` and `go.mod` name no registry, so dx reads it from the files of the project: `.npmrc` and `pnpm-workspace.yaml` for [`npm`](dependency-sets.md#npm), `go_deps.config` and `.bazelrc` for [`go`](dependency-sets.md#go). Without a setting there, dx assumes the public registry.

dx does not read your own `.npmrc`, your environment or the settings of `go env -w`. A registry that only they set stays unseen, and dx can report your private packages as clean. For npm, put the registry in the `.npmrc` or `pnpm-workspace.yaml` of the project. For Go, put `GOPRIVATE` in `go_deps.config`.

If the registry only mirrors the public one, list its URL at the top of `security.toml`. dx then checks its packages like public ones:

```toml
registry_mirrors = ["https://nexus.example.com/repository/pypi-proxy"]
```

- An entry covers its URL and every path below it, for every set. The scheme, the host and the port must match.
- When a host also serves your own packages, list the path of the mirror, not the host.
- Write the URL without a user, a query or a fragment.
- Remove a URL that matches no locked package any more, or a run on the whole workspace fails.

### Yanked versions

A yanked version is one its author withdrew from the registry.

- Cargo sets also check each locked crate in the crates.io sparse index. `uv` sets check each locked package in the PyPI JSON API; a version is yanked when every file of it is.
- A locked yanked version is a `yanked` finding. It fails the run unless `fail_on` leaves out `yanked`.
- Other families have no yanked data and report nothing.

## Secrets

`dx security` scans the workspace for passwords, keys and tokens with the pinned Gitleaks, `@rules_dx//core/quality/artifacts:gitleaks`.

- Set `DX_GITLEAKS_BIN` to an absolute path to run another copy. A relative path is rejected and `PATH` is never searched.
- Without it, dx downloads the tool through Bazel. If that fails, the run exits `1` with `secrets auditor unavailable`.
- Without a `.gitleaks.toml`, the scan uses the default Gitleaks rules.
- A `.gitleaks.toml` in the workspace root must set `useDefault = true` under `[extend]`. Allowlists go in `[[allowlists]]`; an `[allowlist]` table is refused. Every `[[allowlists]]` entry needs a non-empty `description`. The file is reported as a warning.
- A `.gitleaksignore` file has no effect.
- Files git ignores are skipped, and so are folders with [`# dx:exclude`](config.md#leave-out-a-folder). Outside git, every other file is scanned.

To export the Gitleaks path:

```sh
export "$(dx tool_resolve --label @rules_dx//core/quality/artifacts:gitleaks --var DX_GITLEAKS_BIN --print)"
```

## Container images

When the scope holds `oci_deploy` targets, the rule that publishes a container image, `dx security` builds each image and scans it with the pinned trivy against the current trivy database.

- trivy is `DX_TRIVY_BIN` when set, else `@rules_dx//core/quality/artifacts:trivy`.
- Each image adds one line, such as `image //app:image: 0 critical, 2 high, 0 medium, 0 low, 0 unscored`. Each finding has the rule `trivy/<advisory>`.
- Images in a folder with [`# dx:exclude`](config.md#leave-out-a-folder) are scanned only when you pass the image, or the folder it is in. Otherwise dx names them as not checked.
- Findings take the severities of [lock file advisories](#vulnerabilities).
- An `[[exception]]` covers an image finding when its `scanner` is `oci`, or its `path` is a label pattern that matches the `oci_deploy` target, such as `//app/...`.
- With no `oci_deploy` in scope, nothing is built and the output is unchanged.
- Options after `--` go to that image build, such as `dx security -- --config=ci`. They do not combine with `--verify`.
- Under `--offline`, the scan uses the trivy database on disk. With none, it fails with `audit_failed`.

## `security.toml`

`security.toml` in the workspace root exempts findings. Without it nothing is exempted. Every key is in [`security.toml`](config.md#securitytoml) of the config reference.

```toml
[[exception]]
advisory = "GHSA-aaaa-bbbb-cccc"
package = "some-package"
set = "web"
versions = ">=1.2.0, <2.0.0"
reason = "Reviewed; no reachable code path."
expires = "2027-03-01"

[[exception]]
set = "app"
package = "http"
source = "https://github.com/dart-lang/http.git"
revision = "4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e"
reason = "Reviewed at the pinned commit."
expires = "2027-04-24"
```

- An `[[exception]]` for an advisory needs `advisory`, `package`, `versions`, `reason`, `expires` and exactly one of `set`, `path` and `scanner`. `set` is the set's name from [Dependency Sets](dependency-sets.md), such as `web`. `path` and `scanner` accept [image](#container-images) and [lint](quality.md) findings. `versions` uses the range syntax of the set's ecosystem.
- An `[[exception]]` for a [package outside a registry](#packages-outside-a-registry) needs `set`, `package`, `source`, `reason` and `expires`, and `revision` when the message of `dx security` names one. It takes no `advisory`, `versions`, `path` or `scanner`.
- An expired entry fails the run.
- On `//...`, an `[[exception]]` whose `set` is not the name of an audited set fails `dx security`. Use `path` for image targets and `scanner` for a scanner.
- An exception that matches no finding or package in its set fails the run. Remove the entry. An exception for an advisory that would not fail still counts as a match.
- Bad entries print as `<file>:<line>: <entry>: <problem>`.

For editor checks, add this line at the top and run `dx generate`, which writes the schema. Commit it:

```toml
#:schema ./.dx/schema/security.schema.json
```

Expiry uses today's UTC date. Set `DX_AUDIT_TODAY=YYYY-MM-DD` to pin it.

## `license.toml`

`dx license` checks every dependency set and the Bazel modules. Every license finding is an error, so it fails the run at any `--fail-on`. So is a [package list](#package-lists) that `MODULE.bazel` uses without a set.

The policy is `license.toml` in the workspace root. Without it, every scope is distributed, which means that you ship it to others. Then only permissive licenses pass, such as MIT, Apache-2.0, BSD, ISC, Zlib and curl. They are the ones the [Blue Oak Council list](https://blueoakcouncil.org/list) rates Model, Gold, Silver or Bronze. Copyleft licenses fail. A list you leave out of the file keeps its built-in value. A list you set replaces it. Your `blocked`, `deny` and `review` lists win over the built-in permissive licenses. `[policy.families.<family>]` tables add to the built-in ones. An unknown key fails the run. Every key is in [`license.toml`](config.md#licensetoml) of the config reference.

```toml
[policy]
blocked = ["AGPL-3.0-only", "SSPL-1.0"]

[policy.distributed]
allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Unlicense"]
review = ["LGPL-3.0-only", "MPL-2.0"]
deny = ["GPL-3.0-only", "GPL-3.0-or-later"]

[policy.families.ruby]
review = ["Ruby"]

[distribution]
internal = ["//..."]

[[inventory]]
package = "some-gem"
family = "ruby"
license = "MIT"
versions = ">=1.0.0, <3.0.0"
text_present = true
```

- A family is the kind of a dependency set, such as `npm` or `ruby`. It is not the set's name. The family of a [Bazel module](#bazel-modules) is `bazel`.
- `[policy] blocked`, `[policy.distributed] allow|review|deny` and `[policy.families.<family>] review` list license ids. An id in two lists fails the run, so when you move an id to another list, also set the list it was in.
- `[distribution] internal` lists label patterns: `//...` is every scope, `//pkg/...` is `pkg` and below, `//pkg:all` is the targets in `pkg`, anything else is one label. A run is internal only when the entries cover every scope, also with `--here`.
- An internal run fails only on `blocked`, also when the license text does not parse but names a `blocked` id. A distributed run fails on every list and on unlisted ids.
- `MIT`, `Apache-2.0`, `BSD-2-Clause` and `BSD-3-Clause` also need their license text in a distributed run, or the finding is `license/missing-notice-text`. `--accept` does not cover that finding: add an `[[inventory]]` entry with the text, or write the `[[exception]]` yourself.
- `[[inventory]]` needs `package`, `family`, `license` and `versions`. `versions` uses the range syntax of the ecosystem. In `ansible`, `bazel`, `bicep`, `dub`, `fpm`, `luarocks`, `powershell` and `zig` it is one exact version. `*` matches every version, also a package without one. `text_present` says the text ships with the package. `texts = [{ url = "https://...", sha256 = "<hex>" }]` pins license texts by URL and lowercase SHA-256 and implies `text_present`. Each URL must be `https://` and end in a file name. For a text inside an archive, pin the archive with `url` and `sha256`, and add `member = "<path in the archive>"` and `text_sha256 = "<hex>"`. `redistributable = false` records that the text may not be copied elsewhere. `copyright = ["..."]` adds copyright lines and needs `texts`. A bad entry fails the run as an invalid policy. `dx license` checks every entry, whatever the scope.
- dx reads the license of a cargo crate from the crate itself, and of a [Bazel module](#bazel-modules) from its source. It downloads them through Bazel when needed. Every other package needs `[[inventory]]`. Without it, its license is `UNKNOWN`, which fails a distributed run. See [the first run](#the-first-run-fails). An `[[inventory]]` entry also overrides what dx reads.
- `[[exception]]` needs `package`, `family`, `license`, `versions`, `reason` and `expires`. It covers a finding when `package`, `family`, `license` and `versions` match. Expiry and unmatched entries fail as in `security.toml`.

For editor checks, use `#:schema ./.dx/schema/license.schema.json` in the same way as in [`security.toml`](#securitytoml). `DX_AUDIT_TODAY` applies here too.

### The first run fails

Without a `license.toml`, `dx license` treats your project as software that you ship to others. In a new project it then usually fails, with one of these findings for most packages:

```text
uv.lock: error: pytest@9.2.0 license UNKNOWN denied in distributed [license/UNKNOWN]
Cargo.lock: error: which@8.0.6 license MIT missing-notice-text in distributed [license/missing-notice-text]
```

`UNKNOWN` means that dx does not know the license. It reads licenses only for cargo crates and [Bazel modules](#bazel-modules). `missing-notice-text` means that nothing says where the license text is.

If you don't ship the project, say so in `license.toml`:

```toml
[distribution]
internal = ["//..."]
```

`dx license` then fails only on the licenses in `blocked`. It can't warn about a package whose license is `UNKNOWN`.

If you ship it, look up the license of each package and add an entry:

```toml
[[inventory]]
package = "pytest"
family = "uv"
license = "MIT"
versions = "*"
text_present = true
```

Set `text_present` only when the license text ships with the package.

## Accept a finding

```sh
dx security --accept GHSA-aaaa-bbbb-cccc:some-package --reason "Reviewed; no reachable code path." --expires 2027-03-01
dx license --accept some-package --reason "Reviewed by legal." --expires 2027-03-01
```

`--accept` runs the audit and appends an `[[exception]]` to `security.toml` or `license.toml` for each finding it names. The entry's `versions` pins the installed version. `--accept package:<set>:<package>:<source>[:<revision>]` appends an `[[exception]]` for a [package outside a registry](#packages-outside-a-registry).

- `--reason` and `--expires` are required. Either one without `--accept` exits `2`.
- `--accept` with `--fail-on` or `--report` exits `2`.
- An `--accept` that matches no finding exits `2` and leaves the file unchanged.
- An entry that is already there is not added again. It gets the new `--reason` and `--expires`.
- The edit keeps comments and order. A missing file is created with the `#:schema` line, and dx writes the schema to `.dx/schema/`. Commit both.

## Verify a downloaded asset

```sh
dx security --verify dx-linux-x86_64.tar.gz --repo devhusdk/rules_dx --bundle dx-sha256sums.txt.sigstore.json
```

`dx security --verify <file> --repo <owner/name>` checks one downloaded asset, such as a release archive, against its Sigstore bundle. It runs no audit, and it does not combine with scopes, `--here`, `--fail-on`, `--report` or `--accept`.

- A bundle from `cosign sign-blob` is checked with `cosign verify-blob`. An attestation bundle from `actions/attest` is checked with `cosign verify-blob-attestation` for SLSA provenance v1.
- cosign is the cosign rules_dx pins. Set `DX_COSIGN_BIN` to an absolute path to use another copy.
- The signing certificate must come from a GitHub Actions workflow in `<owner/name>` (`https://token.actions.githubusercontent.com`). The signer identity is printed.
- `gh attestation verify <file> --repo <owner/name>` runs too, so the [GitHub CLI](https://cli.github.com/) must be on `PATH`.
- A changed byte, a different signer, a missing bundle or a missing `gh` exits `1`.

## Advisory Data

`dx security` downloads current advisory data when it runs. `dx license` uses none. The data is:

- the OSV `all.zip` of each advisory family the scoped locks need, and the CPANSA release JSON for `cpan`;
- yanked versions for each locked cargo crate and `uv` package;
- for [Bazel modules](#bazel-modules) and `zig` packages, the `source.json` of each module from its registry and the OSV advisories of each source;
- the trivy database, when the scope holds `oci_deploy` targets.

The data lands in `.cache/dx/advisory`. Every run without `--offline` asks each source whether its data changed:

- OSV and CPANSA data is downloaded again only when the source reports a change.
- Yanked versions, and the OSV advisories of Bazel modules and `zig` packages, are asked for again every time.
- The trivy database is downloaded again only when its source has a new version. With `DX_ADVISORY_BASE` set, every run downloads it.

A run never falls back to older data. When a source cannot be reached, the run fails.

- When a download fails or its data cannot be parsed, the run fails with `advisory_refresh_failed`. For the trivy database the code is `audit_failed`.
- `--offline` asks and downloads nothing, and uses the data on disk. With none, it fails with `offline_required`. For the trivy database the code is `audit_failed`.
- `DX_ADVISORY_BASE=<url>` reads the downloads from a mirror, except the trivy database: `https://<host>/<path>` becomes `<url>/<host>/<path>`. `https://` and `file://` bases work. A `file://` base cannot answer for Bazel modules and `zig` packages, so dx names them as not checked.
- The trivy database comes from trivy's own source. dx passes no environment variables to trivy, so `TRIVY_DB_REPOSITORY` has no effect.
- To carry the data to an airgapped host, see [Offline bundle](offline-bundle.md).
