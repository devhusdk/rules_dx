# Audit And Update Commands

Use `dx security`, `dx license` and `dx update` to check your dependencies for vulnerabilities, leaked secrets and license problems, and to update them.

```sh
dx security
dx license
dx update --outdated
dx update --apply
dx update --pr
```

All three commands work on dependency sets. A dependency set is one lock file plus the manifests it locks, such as `Cargo.lock` and `Cargo.toml`. You declare it in `MODULE.bazel`, the file where a Bazel workspace lists its modules, through a hub: a module extension call such as `crate.from_cargo` that turns the lock into one external repository. [Dependency Sets](#dependency-sets) lists every hub dx reads.

## `dx security` And `dx license`

`dx security` checks secrets and dependency vulnerabilities. `dx license` checks dependency licenses. Neither changes files, except with `--accept`.

```sh
dx security
dx security --offline --fail-on warning
dx security --report sarif=security.sarif //apps/web/...
dx license --fail-on error //...
dx license --report spdx=sbom.spdx.json --report cyclonedx=sbom.cdx.json
```

```text
dx security [--here] [--offline] [--frozen] [--fail-on info|warning|error] [--report sarif=<dest>] [--accept <advisory>[:<package>]|uncovered:<set> --reason <text> --expires <YYYY-MM-DD>] [scope...] [-- bazel-options...]
dx security --verify <file> --repo <owner/name> [--bundle <file>.sigstore.json]
dx license  [--here] [--offline] [--frozen] [--fail-on info|warning|error] [--report sarif|spdx|cyclonedx=<dest>] [--accept <package> --reason <text> --expires <YYYY-MM-DD>] [scope...]
```

### Flags

| Flag | What it does |
| --- | --- |
| `--here` | Uses the current directory tree. Not with scopes. |
| `--offline` | Runs without network. Uses the newest advisory data on disk, or fails with `offline_required`. |
| `--frozen` | Keeps manifest and lock resolution unchanged. |
| `--fail-on info\|warning\|error` | Fails on findings at this severity or above. Default `warning`. |
| `--report sarif=<dest>` | Writes SARIF, the static analysis results format code hosts read. Repeatable. `-` is stdout. |
| `--report spdx=<dest>` | `dx license` only. Writes an SPDX 2.3 JSON SBOM (software bill of materials) of the scoped dependencies and their licenses. |
| `--report cyclonedx=<dest>` | `dx license` only. Writes a CycloneDX 1.6 JSON SBOM of the scoped dependencies with purl, version and license. |
| `--accept <finding>` | Adds an exception for a finding instead of reporting it. Needs `--reason` and `--expires`. See [Accept a finding](#accept-a-finding). |
| `--reason <text>` | Why the accepted finding is allowed. Needs `--accept`. |
| `--expires <YYYY-MM-DD>` | When the exception must be reviewed again. Needs `--accept`. |
| `--verify <file>` | `dx security` only. Checks a downloaded asset against its Sigstore bundle. Needs `--repo`. |
| `--repo <owner/name>` | The GitHub repository that must have signed the asset. Needs `--verify`. |
| `--bundle <file>` | The Sigstore bundle. Default `<file>.sigstore.json`. Needs `--verify`. |
| `-o`, `--output text\|json` | Sets the output format. |
| `--workspace <dir>` | Uses this workspace directory. |
| `-q`, `--quiet` | Hides summaries. |
| `-v`, `--verbose` | Shows more logs. |
| `--color auto\|always\|never` | Sets color output. |
| `--bazel-startup-option <token>` | Passes one Bazel startup option. Repeatable. |

`dx security` passes options after `--` to the [container image](#container-images) build. `dx license` takes none and exits `2` with them.

### Scopes

A scope is a dependency set name, a package or a target. A target is something Bazel can build, named by a label such as `//apps/web:server`. `//...` means every package in the workspace. With no scope, both commands run `//...`. See [Scope Defaults](scope-defaults.md).

- A scope selects sets by path. A set's paths are the directories of its manifests and locks, except `MODULE.bazel`.
- A `...` scope selects the nearest set above it plus every set under it. A package selects its path's set.
- A path that names a manifest or lock, such as `//apps/rs:Cargo.lock`, selects only its owner.
- The root package belongs to sets whose path is `.`. `//:x` and `//:` select them; `//pkg:x` and `//pkg/...` never do.
- Overlapping paths select every owner. `//...` and `MODULE.bazel` select every set.
- Each set reads its whole lock file.
- A scope that owns no set exits `2`.

### Output

Text prints one line per finding:

```text
<path>: <severity>: <message> [<tool>/<rule>]
```

Lines go to stderr when a report goes to stdout.

JSON emits one `diagnostic` event per finding with `tool`, `rule`, `path`, `severity` and `message`.

- Vulnerability: tool `vuln`, rule `vuln/<advisory>`, `package` with `name`, `version` and `fixed`.
- License: tool `license`, rule `license/<license>`, `package` with `name`, `version` and `license`.
- Secret: the Gitleaks rule id, for example `gitleaks/aws-key`.
- A clean family emits a `notice`: `audit_security_clean` or `audit_license_clean`.
- A failed family emits an `error`: `advisory_refresh_failed` (advisory data that could not be downloaded or read), `offline_required` or `audit_failed`.

Reports:

- A relative destination is relative to the workspace root. Parent directories must exist.
- Two reports with the same destination fail before anything runs.
- A failed write keeps the previous file.
- SPDX and CycloneDX reports are sorted and dated from `SOURCE_DATE_EPOCH` or `DX_AUDIT_TODAY`, so reruns match byte for byte. Pass both to get them from one audit.

### Exit codes

`dx security` and `dx license` share these.

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | A finding at or above `--fail-on`, an unassessed package, `offline_required`, an expired or unmatched exception, a `security.toml`, `license.toml` or `Cargo.toml` that dx cannot read or parse, a failed `--verify`, or another operational failure. |
| `2` | Usage error, a scope that owns no set, an `--accept` that matches no finding, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load. |
| `3` | dx could not read `MODULE.bazel`, or `--accept` could not read or write `security.toml` or `license.toml`, for example because of file permissions. |

### Vulnerabilities

`dx security` matches each set's lock file against the current advisories of its family. See [Advisory Data](#advisory-data).

- Families with advisory data: `cargo`, `go`, `maven`, `npm`, `nuget`, `pypi` for `uv` sets, `rubygems` for `ruby` sets, and the families named under [Dependency Sets](#dependency-sets). The `npm-*` sets share the `npm` advisories.
- `luarocks`, `dub`, `fpm` and `powershell` sets have no advisory data. When such a set locks a package, the run fails with `no advisory backend for ...` until an [`[[uncovered]]`](#securitytoml) entry names the set.
- `zig`, `ansible` and `bicep` sets are not checked. The summary names every set without advisory data as `no advisory coverage for <sets>`.
- A version dx cannot parse marks the package unassessed with `unsupported version syntax`, and the run exits `1`.
- The run fails when the lock file that holds a set's versions is missing, unreadable or has merge conflict markers.
- npm reads `pnpm-lock.yaml` (`lockfileVersion` 9.0), `package-lock.json` (`lockfileVersion` 3) and `yarn.lock`. Each finding names its lock file.
- A lock file without a dependency set (`mix.lock`, `pubspec.lock`, `poetry.lock` and others) is a warning finding. An `[[uncovered]]` entry whose `set` is the file path silences it.
- Each advisory has a kind: `vulnerability`, `unsound`, `unmaintained` or `notice`. Only kinds in `fail_on` of `security.toml` fail the run. By default every kind fails.
- Critical, high and unscored advisories are errors, medium and moderate ones are warnings and low ones are info. `--fail-on` decides which fail the run.

Yanked versions:

- Cargo sets also check each locked crate in the crates.io sparse index. `uv` sets check each locked package in the PyPI JSON API; a version is yanked when every file of it is.
- A locked yanked version is a `yanked` finding. It fails the run unless `fail_on` leaves out `yanked`.
- Other families have no yanked data and report nothing.

### Secrets

`dx security` scans the workspace with the pinned Gitleaks, `@rules_dx//core/quality/artifacts:gitleaks`.

- Set `DX_GITLEAKS_BIN` to an absolute path to run another copy. A relative path is rejected and `PATH` is never searched.
- Without it, dx resolves the label through Bazel. If no artifact is found, the run exits `1` with `secrets auditor unavailable`.
- Without a `.gitleaks.toml`, the scan uses the default Gitleaks rules.
- A `.gitleaks.toml` in the workspace root must start with `[extend]` and `useDefault = true`. Every `[[allowlists]]` entry needs a non-empty `description`. The file is reported as a warning.
- A `.gitleaksignore` file has no effect.
- Files git ignores are skipped. Outside git, every file is scanned.

To export the Gitleaks path:

```sh
export "$(dx tool_resolve --label @rules_dx//core/quality/artifacts:gitleaks --var DX_GITLEAKS_BIN --print)"
```

### Container images

When the scope holds `oci_deploy` targets, `dx security` builds each image and scans it with the pinned trivy against today's trivy database.

- trivy is `DX_TRIVY` when set, else `@rules_dx//core/quality/artifacts:trivy`.
- Each image adds one line, such as `image //app:image: 0 critical, 2 high, 0 medium, 0 low, 0 unscored`. Each finding has the rule `trivy/<advisory>`.
- Findings take the severities of [lock file advisories](#vulnerabilities).
- An `[[exception]]` covers an image finding when its `set` is `oci` or a label pattern that matches the `oci_deploy` target, such as `//app/...`.
- With no `oci_deploy` in scope, nothing is built and the output is unchanged.
- Options after `--` go to that image build, such as `dx security -- --config=ci`. They do not combine with `--verify`.
- Under `--offline`, the scan uses the newest trivy database on disk. With none, it fails with `advisory_refresh_failed`.

### `security.toml`

`security.toml` in the workspace root exempts findings. Without it nothing is exempted. Keys are in [Config Reference](config.md).

```toml
[[exception]]
advisory = "GHSA-aaaa-bbbb-cccc"
package = "some-package"
set = "web"
versions = ">=1.2.0, <2.0.0"
reason = "Reviewed; no reachable code path."
expires = "2027-03-01"

[[uncovered]]
set = "powershell"
reason = "PowerShell Gallery publishes no advisories."
expires = "2027-04-24"
```

- An `[[exception]]` needs `advisory`, `package`, `set`, `versions`, `reason` and `expires`. `set` is the set's name from [Dependency Sets](#dependency-sets), such as `web`. `versions` uses the range syntax of the set's ecosystem.
- An `[[uncovered]]` entry needs `set`, `reason` and `expires`.
- An expired entry fails the run.
- An exception that matches no finding in its set fails the run. An exception for an advisory that would not fail still counts as a match.
- Bad entries print as `<file>:<line>: <entry>: <problem>`.

### `license.toml`

`dx license` checks every dependency set and the Bazel modules. Every license finding is an error, so it fails the run at any `--fail-on`.

The policy is `license.toml` in the workspace root. Without it, every scope is distributed and only `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC` and `Unlicense` pass. An unknown key fails the run.

```toml
[policy]
blocked = ["AGPL-3.0-only", "SSPL-1.0"]

[policy.distributed]
allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Unlicense"]
review = ["LGPL-3.0-only", "MPL-2.0"]
deny = ["GPL-3.0-only", "GPL-3.0-or-later"]

[policy.sets.ruby]
review = ["Ruby"]

[distribution]
internal = ["//..."]

[[inventory]]
package = "some-gem"
set = "ruby"
license = "MIT"
versions = ">=1.0.0, <3.0.0"
text_present = true
```

- In this file, `set` and `<set>` are the family, such as `npm` or `ruby`, not the set's name.
- `[policy] blocked`, `[policy.distributed] allow|review|deny` and `[policy.sets.<set>] review` list license ids. An id in two lists fails the run.
- `[distribution] internal` lists label patterns: `//...` is every scope, `//pkg/...` is `pkg` and below, `//pkg:all` is the targets in `pkg`, anything else is one label. A run is internal only when the entries cover every scope, also with `--here`.
- An internal run fails only on `blocked`, also when the license text does not parse but names a `blocked` id. A distributed run fails on every list and on unlisted ids.
- `MIT`, `Apache-2.0`, `BSD-2-Clause` and `BSD-3-Clause` also need their license text, or the finding is `license/missing-notice-text`.
- `[[inventory]]` needs `package`, `set`, `license` and `versions`. `versions` uses the range syntax of the ecosystem. In `ansible`, `bicep`, `dub`, `fpm`, `luarocks`, `powershell` and `zig` it is one exact version. `*` matches every version, also a package without one. `text_present` says the text ships with the package. `texts = [{ url = "https://...", sha256 = "<hex>" }]` pins license texts by URL and lowercase SHA-256 and implies `text_present`. Each URL must be `https://` and end in a file name. `copyright = ["..."]` adds copyright lines and needs `texts`. A bad entry fails the run as an invalid policy. `dx license` checks every entry, whatever the scope.
- dx reads the license of a cargo crate from the crate itself, and downloads the crate through Bazel when needed. For `npm` it reads the license in `package-lock.json`. For everything else, `[[inventory]]` is the source. A package without a license is `UNKNOWN`, which fails a distributed run. An `[[inventory]]` entry also overrides what dx reads.
- `[[exception]]` needs `package`, `set`, `license`, `versions`, `reason` and `expires`. It covers a finding when `package`, `set`, `license` and `versions` match. Expiry and unmatched entries fail as in `security.toml`.

Add `#:schema https://github.com/devhusdk/rules_dx/releases/latest/download/security.schema.json` (or `license.schema.json`) at the top of either file for editor checks.

Expiry and the advisory cache day use today's UTC date. Set `DX_AUDIT_TODAY=YYYY-MM-DD` to pin it.

### Accept a finding

```sh
dx security --accept GHSA-aaaa-bbbb-cccc:some-package --reason "Reviewed; no reachable code path." --expires 2027-03-01
dx security --accept uncovered:powershell --reason "No advisory source." --expires 2027-03-01
dx license --accept some-package --reason "Reviewed by legal." --expires 2027-03-01
```

`--accept` runs the audit and appends an `[[exception]]` to `security.toml` or `license.toml` for each finding it names. The entry's `versions` pins the installed version. `--accept uncovered:<set>` appends an `[[uncovered]]` entry.

- `--reason` and `--expires` are required. Either one without `--accept` exits `2`.
- An `--accept` that matches no finding exits `2` and leaves the file unchanged.
- An entry that is already there is not added again.
- The edit keeps comments and order. A missing file is created with the `#:schema` line.

### Verify a downloaded asset

```sh
dx security --verify dx-linux-x86_64.tar.gz --repo devhusdk/rules_dx --bundle dx-sha256sums.txt.sigstore.json
```

`dx security --verify <file> --repo <owner/name>` checks one downloaded asset, such as a release archive, against its Sigstore bundle. It runs no audit, and it does not combine with scopes, `--here`, `--report` or `--accept`.

- A bundle from `cosign sign-blob` is checked with `cosign verify-blob`. An attestation bundle from `actions/attest` is checked with `cosign verify-blob-attestation` for SLSA provenance v1.
- cosign is the cosign rules_dx pins. Set `DX_COSIGN_BIN` to an absolute path to use another copy.
- The signing certificate must come from a GitHub Actions workflow in `<owner/name>` (`https://token.actions.githubusercontent.com`). The signer identity is printed.
- `gh attestation verify <file> --repo <owner/name>` runs too, so the [GitHub CLI](https://cli.github.com/) must be on `PATH`.
- A changed byte, a different signer, a missing bundle or a missing `gh` exits `1`.

## Advisory Data

`dx security` and `dx license` download current advisory data when they run:

- the OSV `all.zip` of each advisory family the scoped locks need, and the CPANSA release JSON for `cpan`;
- yanked versions for each locked cargo crate and `uv` package;
- the trivy database, when the scope holds `oci_deploy` targets.

The data lands in `.cache/dx/advisory/<YYYY-MM-DD>/`, named by today's UTC date. Later runs that day reuse it. A download that day removes the same file from older days.

- A download or conversion that fails is `advisory_refresh_failed`. The run is never clean.
- `--offline` downloads nothing and uses the newest day on disk that has the file. With none, it fails with `offline_required`.
- `DX_ADVISORY_BASE=<url>` reads every download from a mirror: `https://<host>/<path>` becomes `<url>/<host>/<path>`. `https://` and `file://` bases work.
- The trivy database comes from trivy's own source. Set `TRIVY_DB_REPOSITORY` to use a mirror.
- To carry a day to an airgapped host, see [Offline bundle](offline-bundle.md).

## Tool Resolution

```sh
dx tool_resolve --label @rules_dx//core/quality/artifacts:gitleaks --var DX_GITLEAKS_BIN --print
```

`dx tool_resolve` runs `bazel cquery --output=files` for the label and writes the absolute artifact path to a variable. An `external/` path is read under `bazel info output_base`. Any other path is a built output, read under `bazel info execution_root`, so build the label first.

| Flag | What it does |
| --- | --- |
| `--label <label>` | Pinned tool label. Required. |
| `--var <name>` | Variable that receives the path. Required. |
| `--bazel <path>` | Bazel binary. Default `bazel`. |
| `--workspace <dir>` | Directory for the inner Bazel commands. Default `BUILD_WORKSPACE_DIRECTORY`, else the current directory. |
| `--env-file <path>` | File that receives `VAR=path`. Default `GITHUB_ENV`. |
| `--print` | Prints `VAR=path` instead of writing a file. |
| `-- <args>` | Passed to the inner cquery. |

A failure prints `tool_resolve_failed: <reason>` and exports nothing. Exit `0` on success, `1` on a resolution failure, `2` on a usage error.

## `dx update`

`dx update` checks your dependency sets by default. `--apply` writes the updates.

```sh
dx update
dx update --apply
dx update --apply go
dx update --outdated
dx update --apply --prune --add-missing crates
dx update --pr crates
dx update --apply crates:anyhow 1.0.100
```

```text
dx update [--apply [--prune] [--add-missing]] [--offline] [--frozen] [selector ...]
dx update --outdated [--fail-on info|warning|error] [selector ...]
dx update --pr [--automerge=none|patch|minor|all] [--min-age=<days>] [--allow-major] [--max-prs=<n>] [--export=<dir>] [--frozen] [selector ...]
dx update [--apply] [--offline] [--frozen] <set:package> <version>
dx update --apply <set:package>
```

### Flags

| Flag | What it does |
| --- | --- |
| `--apply` | Writes the updates instead of only checking. |
| `--prune` | Needs `--apply`. Removes unused dependencies from the manifests. Not with `--frozen` or `--pr`. |
| `--add-missing` | Needs `--apply`. Declares imported but undeclared dependencies at their latest stable version. Not with `--frozen`, `--offline` or `--pr`. |
| `--outdated` | Lists packages whose newest stable version is outside the declared range. Not with `--apply` or a version. |
| `--pr` | Opens or refreshes one pull request per dependency set. Not with `--outdated`, `--apply`, `--offline` or a version. |
| `--automerge=none\|patch\|minor\|all` | Auto-merge level. Default `patch`. Needs `--pr`. |
| `--min-age=<days>` | Skips versions published fewer than this many days ago. Default `7`. `0` turns it off. At most `36500`. Needs `--pr`. |
| `--allow-major` | Includes major version updates. Needs `--pr`. |
| `--max-prs=<n>` | Opens no new pull request once `n` `dx-update/` pull requests are open. Default `5`. Needs `--pr`. |
| `--export=<dir>` | Writes each update to this directory and changes nothing on GitHub. Needs `--pr`. See [Export](#export). |
| `--offline` | Runs without network. A set that needs a download fails with `offline_required`. |
| `--frozen` | Keeps manifests and locks unchanged. `--apply` fails with `frozen_locked` when a resolver would write. |
| `--fail-on info\|warning\|error` | Only `--outdated` reads it. Unused and missing dependencies are warnings, so `warning` (the default) and `info` exit `1` when any is listed. |
| `--bazel-startup-option <token>` | Passed to the Bazel runs of `cargo`, `maven`, `npm` and `nuget` sets. Repeatable. |
| `-o`, `--output text\|json` | Sets the output format. JSON streams events while the command runs. |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color` | Global flags, as for `dx security`. |

`--report` and options after `--` exit `2`.

### Selectors

- A set name, such as `crates` or `go`.
- `set:package`, such as `web:vue`, to limit the run to one package.
- A label or path, such as `apps/web`, `//apps/web/...` or `//...`.
- The built-in names `bazel`, `containers`, `github-actions` and `pins`.

No selector selects every set. Unknown names and unowned paths exit `2` and list the valid names.

### Check and apply

A check validates the selected sets and writes nothing. `--apply` refreshes the locks.

- `--apply` runs Bazel for `cargo`, `maven` and `npm` sets.
- `uv`, `ruby`, `cabal` and `cpan` sets run their lock tool in check mode: current, or failed when stale.
- `ansible`, `bicep`, `dub`, `fpm`, `luarocks`, `nuget`, `powershell` and `zig` sets run the resolver their `setup.hubs` entry names: a check passes `--check` and fails the set when the lock is stale; `--apply` rewrites the lock. `--offline` fails with `offline_required`, and a `set:package` selector is refused.
- `go` sets compare a freshly generated `go.sum` with the committed one.
- Sets dx cannot check report `unsupported` and fail the run. Refresh them with `dx update --apply <set>`. A bare `dx update` exits `1` when any set is unsupported.
- Checks that run Bazel (`npm`, `cargo`, `maven`) restore any manifest or lock they changed and fail the set with `check_wrote`, naming the restored paths.
- When a set fails under `--apply`, dx puts its manifests and locks back as they were and names them in the failure line: `<paths> (restored)`. The other sets keep their updates. If dx cannot put a file back, the line names the file and what to do.
- When no set was updated, dx also puts `MODULE.bazel.lock` back. When `--prune` or `--add-missing` fails, it puts every selected set back. Both print `dx: update_restored: <paths> (restored)` on stderr.
- When the updated sets are fine but `MODULE.bazel.lock` cannot be refreshed, the run fails, restores that file and prints the `bazel mod deps` command to run after you fix the error.
- If you stop dx during an update, it restores nothing. Review the changes with `git diff`.
- A check with `--offline` adds `--repository_disable_download` for Bazel sets, or the tool's offline flag.
- For every set, `--apply --offline` fails with `offline_required` and `--apply --frozen` fails with `frozen_locked`, unless [Dependency Sets](#dependency-sets) says otherwise.

`--prune` deletes the one-line declarations that `--outdated` lists as `unused:` from `cargo`, `npm`, `uv`, `go` and `ruby` manifests, then refreshes the locks. Multi-line and table declarations stay. Each removal prints on stderr:

```text
dx: update_pruned: <set>: <name> (removed from <manifest>:<line>)
```

`--add-missing` declares the imports that `--outdated` lists as `missing:` for `cargo`, `npm`, `uv` and `ruby` sets, at the latest stable version, then refreshes the locks once. Each addition prints on stderr:

```text
dx: update_added: <set>: <name> <version> (added to <manifest>)
```

### Output

JSON emits `command_started`, then per set one `notice` (`update_set_success`, `update_set_current`, `update_set_pinned`, `update_set_blocked`) or one `error` (`update_failed`, `update_set_unsupported`, `offline_required`, `frozen_locked`, `backend_unavailable`). An applied set emits one `change` event per edited file before its success notice. A failed run emits an `update_recovery` notice. Every run ends with `command_finished`.

Text prints `dx: <code>: <message>` on stderr per failure, then a count of updated, current, pinned, unsupported, failed and blocked sets. A failed run prints the rerun command: `dx update --apply <sets>` after `--apply`, or `dx update <sets>` after a check. If other sets were updated, it also prints `git checkout -- <paths>` with the files they changed, in case you want to discard them. When a check finds a missing lock, or its check tool exits nonzero, the set's failure line also names `dx update --apply <set>`, which creates or refreshes the lock; after `--offline` it also suggests rerunning the check online, since a stale lock and an uncached input fail the same way. A failed `set:package` selection reruns with the same selection; an unsupported one reruns the whole set.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | A set is unsupported, failed or blocked; a pending widen without `--apply`; a failed lookup; an unused or missing dependency at `--fail-on`; a refreshed `MODULE.bazel.lock` with an entry other than `general`; or another operational failure. |
| `2` | Usage or scope error, an unknown set, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load. |
| `3` | A read or write failure, a tool that dx finds but cannot start, or a `git` that cannot start or times out. |

A manifest that dx cannot parse, a missing or non-UTF-8 manifest, `.bazelversion`, workflow directory or commit JSON file, a refused edit, a dirty working tree, a `git` that exits nonzero, and a GitHub request that is refused all exit `1`.

### Outdated

```sh
dx update --outdated
dx update --outdated crates
dx update --outdated github-actions bazel:.bazelversion
```

`--outdated` reads registries, writes nothing and starts no Bazel build. It ignores yanked versions and prereleases. It skips path, git, workspace and renamed entries; the npm specs `workspace:`, `file:`, `link:`, `portal:`, `catalog:`, `npm:`, `git`, `github:`, `http` and `owner/repo`; and PyPI direct references or requirements without a version specifier.

When a manifest has merge conflict markers, the lookup of its set fails and names the file. Resolve the conflict, then run it again.

| Set | Source |
| --- | --- |
| `bazel` | Each `bazel_dep` in `MODULE.bazel` against the Bazel Central Registry. Skips modules with a path, git or archive override, and modules that an included file overrides. Skips `rules_dx`: run `dx upgrade`. |
| `cabal` | `build-depends` of the `.cabal` file next to `cabal.project`, at their `cabal.project.freeze` pin, against the newest non-deprecated version on `hackage.haskell.org/package/<name>/preferred`. |
| `cargo` | crates.io. |
| `composer` | Direct `require` and `require-dev` of `composer.json`, at their `composer.lock` version, against `repo.packagist.org/p2/<vendor>/<name>.json`. Skips `php`, `ext-*` and packages missing from the lock. |
| `cpan` | `requires` modules of `cpanfile` against the latest release on MetaCPAN. |
| `dub` | Selections of `dub.selections.json` against `code.dlang.org` (`/api/packages/<name>/latest`). Skips branch pins such as `~master`. Prints no apply command. |
| `go` | Direct `require` lines of `go.mod` against proxy.golang.org. Skips indirect and replaced modules. |
| `hex` | `packages` of `hex.lock.json` against hex.pm. |
| `julia` | `[deps]` of `Project.toml`, as locked in `Manifest.toml`, against the General registry (`Versions.toml`). Skips standard libraries without a locked version. |
| `maven` | Literal `maven.install` coordinates, at their locked version, against Maven Central. Ignores snapshot, alpha, beta, rc and milestone versions. |
| `npm` | `dependencies`, `devDependencies` and `optionalDependencies` against the npm registry. |
| `nuget` | `nuget` lines of `paket.dependencies` against nuget.org. Lists the newest stable version also when in range. |
| `ruby` | Versioned `gem` lines of the Gemfile against rubygems.org. Lists the newest version also when in range. |
| `swiftpm` | Pins against the newest semver tag on GitHub. |
| `uv` | `project.dependencies`, `project.optional-dependencies` and `dependency-groups` against PyPI. |

Other sets print an `update_outdated_unsupported` warning. A `set:package` selector limits the lookup.

Built-in selectors also run with no selector, except `bcr:newest`:

- `github-actions` checks every remote `uses:` pin in `.github/workflows`. `github-actions:<owner>/<repo>` checks one repo. A pin is read from its tag (`@v4`) or from a trailing comment (`@<sha> # v4.1.0`).
- `bazel` checks the Bazel modules and `.bazelversion`. `bazel:<module>` checks one module, and `bazel:.bazelversion` only `.bazelversion`. Both skip the patched Bazel that `dx init` pins, which `dx upgrade` moves.
- `containers` compares each `oci.pull` digest in `MODULE.bazel` with the current digest of the image's `latest` tag. `containers:<name>` checks one pull. Apply a new digest with `dx update containers:<name> sha256:<digest> --apply`.
- `pins` checks each `pins.json` a top-level `<dir>/lang.json` lists. A file with `cells` is one package, `pins:<path>`, against the latest GitHub release or gem. Each `archives` or `tools` entry is one package, `pins:<path>#<name>`. dx follows the first of its URLs that names a GitHub release tag holding its `version`, wherever that URL is in the list. An entry with no such URL is skipped, and the output names it with the reason. So is every other top-level key that holds a SHA-256 or a version, such as `playwright` in `typescript/pins.json`: change it by hand. A file with a `suite` pins Ubuntu packages, and its version is the date of the `snapshot.ubuntu.com` archive they come from; it is listed when a pinned package changed since. `pins:<path>` also checks a `pins.json` that no `lang.json` lists, such as `core/jammy/pins.json`. In a rules_dx checkout, `pins` also checks the quality tools in `core/quality/artifacts/pins.json`: each tool is one package, `pins:<path>#<tool>`, against the latest release on GitHub or PyPI, whichever its `release_page` names. A tag may write the version with another separator or with none, such as `2026-09-27` for `20260927`. A newer version with no publish date is a failed lookup. A GitHub release is as new as its newest asset, so an asset that is replaced starts `--min-age` again. A download must match the SHA-256 its publisher lists: the digest of a GitHub release asset, the checksum rubygems.org lists, the build list of `builds.hex.pm`, or the `.sha256` file of `archive.apache.org` and `dl.static-php.dev`. A download that does not match is an error. A download with no listed SHA-256 is pinned as it is. `--apply` and the pull request say where each digest comes from: `GitHub digest`, `publisher checksum` or `own download compared with nothing`. For a quality tool, the source is the `checksum_source` in `core/quality/artifacts/lock.json`, when it has one.
- `bcr:newest` is for a rules_dx checkout. It writes `core/modules/bcr_newest.json`: the newest stable version in the Bazel Central Registry (BCR) of each `bazel_dep` in `MODULE.bazel`. Modules with a `local_path_override`, `git_override` or `archive_override` are left out.
- Pins with no readable version, repos with no release, modules that are not in the Bazel Central Registry, quality tools released elsewhere, and `pins.json` entries and keys dx cannot follow print `<set>:<package>: unknown (<reason>)` and an `update_outdated_unknown` warning, with `--outdated` and with `--pr`. The exit code is unchanged.
- Set `GH_TOKEN` or `GITHUB_TOKEN` to raise GitHub's limit of 60 requests an hour. The token goes to `api.github.com` only.

Text prints one line per package: declared version, newest version, publish time and the apply command. Ruby lines say `edit Gemfile, then bundle lock`. JSON emits `command_started`, one `update_outdated` notice per package (`scope` is `<set>:<package>`, `related_command` is `dx update <set>:<package> <version>`, absent for Ruby), one `update_outdated_lookup_failed` error per failed lookup, and `command_finished`.

Apply a listed version with `dx update <set>:<package> <version> --apply`. Refresh in-range versions with `dx update --apply <set>`.

When a `maven` resolution picked another version than an artifact asks for, it prints `<set>:<group>:<artifact>: overridden (...)` and an `update_outdated_overridden` warning naming both. The exit code is unchanged.

Unused and missing dependencies:

- For `cargo`, `npm`, `uv`, `go` and `ruby` sets, `--outdated` also lists declared dependencies that nothing under the manifest's directory uses: `unused: <set>: <name> (declared in <manifest>:<line>)`. JSON emits an `update_unused` warning with `scope` `<set>:<name>`.
- `cargo` sets with a hub: an entry is unused when no target depends on its hub label, read from the direct inputs of the workspace's targets without loading their dependencies, so `build.rs` and `select` branches count. A crate also counts as used through its binary tool label (`@crates//ripgrep__rg`). If the query fails, dx scans the sources instead.
- `go`, `ruby` and `cc` sets: an entry is used when any target's deps name it.
- `npm`: a dependency is used when a BUILD target depends on its `node_modules` label.
- Entries in the manifest's own ignore list are not reported: `[package.metadata.cargo-machete] ignored` for `cargo`, `[tool.deptry.per_rule_ignores] DEP002` for `uv`.
- Targets tagged `dx-keep` are skipped.
- `go` sets also list imports under the manifest's directory that no `require` covers: `missing: <set>: <import> (imported in <file>:<line>)`. Nested modules, `vendor` and `testdata` are skipped. Add a `require` to `go.mod` to fix it.
- `cargo`, `npm`, `uv` and `ruby` sets list packages that the lock (`Cargo.lock`, `pnpm-lock.yaml`, `uv.lock`, `Gemfile.lock`) holds but the manifest does not declare, when a source under the manifest's directory imports them. Workspace and path members are not candidates. A package imported under another name (`PyYAML` as `yaml`) is not found.
- `cargo` sets with a hub also list a hub label that a target depends on but the manifest does not declare: `missing: <set>: <name> (used by <label>)`, with the first such target. A crate both checks find prints once.
- JSON emits an `update_missing` warning per missing entry.
- The run exits `1` when any unused or missing entry is listed, unless `--fail-on=error`.
- Fix them with `dx update --apply --prune` and `dx update --apply --add-missing`.

`--offline` fails with `offline_required`.

| Code | Meaning |
| --- | --- |
| `0` | Lookups finished, also with outdated packages. |
| `1` | A lookup failed, dx could not parse a manifest or lock, or an unused or missing entry at `--fail-on`. |
| `2` | Usage or scope error, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load. |
| `3` | dx could not read a manifest, lock or source file, or could not start Bazel, for example because of file permissions. |

### Pull requests

```sh
dx update --pr
dx update --pr --automerge=none --max-prs=2
```

`--pr` needs `git`, a GitHub token in `GITHUB_TOKEN` or `GH_TOKEN`, a clean working tree and a checked-out branch. That branch is the pull request base. It talks to GitHub through its API, at `GITHUB_API_URL` when set, and reads the repository from `GITHUB_REPOSITORY` or the `origin` remote. It covers the same sets as `--outdated`, including GitHub Actions pins and `.bazelversion`. Bazel modules are the exception: name them, as in `dx update --pr bazel` or `dx update --pr bazel:rules_php`.

Each dependency set gets one pull request on `dx-update/<set>`, such as `dx-update/github-actions`. Characters other than letters, digits, `.`, `_` and `-` become `-` in branch names.

A `<set>:<package>` selector gives each picked package its own pull request on `dx-update/<set>--<package>`, such as `dx-update/bazel--rules_php`. A run over the whole set leaves out a package while its own pull request is open, and never closes that pull request:

```bash
dx update --pr --allow-major --automerge=none bazel:rules_php
```

The sets run one after another. The one that waited longest goes first: dx compares the last commit on `origin/dx-update/<set>` and the last merged `Update <set> dependencies` commit, and a set with neither goes before the others. Each day another set takes the first place, so a set that fails every day cannot keep the others from their turn.

For each set, dx:

1. Resets the branch to the base commit.
2. Drops released patches in a workspace with `patches/upstream.py`, as in rules_dx itself. See [Patches](#patches).
3. Widens each package. One that fails is undone and left out. Then runs `dx update --apply <set>`. Built-in sets are only widened. When that changes `MODULE.bazel`, dx also refreshes `MODULE.bazel.lock`.
4. Runs `dx check`, which also runs the tests. When it fails and the set updates several packages, dx looks for the packages that break it by checking the updates in halves, and leaves those out.
5. Commits. If `origin` has the same files on the same base and a pull request is open, it does not push. It edits the title and body when they differ and prints `updated the text of #<n>`, or else `unchanged #<n>`.
6. Pushes with `--force-with-lease`. If the base moved or a newer version appeared, it rebuilds and pushes again.
7. Edits the open pull request or creates one.
8. Sets auto-merge by `--automerge`.

After the first failed check, dx also runs `dx check` once on the base commit. When that fails too, the error says `the check fails without the updates`, and dx tries only the sets that fix an advisory or drop a patch.

A left-out package prints `<set>:<package> <old> -> <new> was not applied: <reason>` or `... failed the check: <reason>`, the body lists it, and the exit code is `1`. The rest of the set is still published.

A set in which every package fails is reset and not pushed; the next set runs. The base branch is checked out again at the end.

Auto-merge:

- It turns on auto-merge with the squash method. The repository must allow auto-merge, or the line ends with `auto-merge not enabled: ...` and the exit code is unchanged.
- The base branch must require a status check or a workflow, in branch protection or in a ruleset. When it requires none, or GitHub does not say, auto-merge is off, the line ends with `auto-merge left off: ...` and the exit code is unchanged.
- It also sets auto-merge on an `unchanged` pull request, so one that was opened before the check was required gets it on the next run.
- For a `0.x` version, a minor bump counts as major.
- A refresh that raises a pull request above the level turns auto-merge off.
- A version with no publish date is kept, and the body says `age unknown`. For `pins` it is a failed lookup instead.
- A `pins` update is merged like any other package. The body says where the digest of each download comes from, and names each quality tool whose checksum comes from another source than before. An update fails when the pinned download has a published checksum and the new one has none.

The body lists each package as `old -> new` with:

- its registry link, except for container images;
- compare and release links when the registry names a GitHub repository (cargo and ruby read it from the crates.io and rubygems.org metadata). Tag names come from `git ls-remote --tags`, matching `v`, `<package>@v`, `<package>-v` and `<package>-` forms. With no match, the body links the releases page only. A failed metadata fetch leaves only the registry link;
- a `prerelease` mark;
- the changed lock files with line counts.

Skips:

- A skipped package prints `skipped <set>:<package> <old> -> <new>: <reason>` with `major` or `too new`. JSON emits an `update_pr_skipped` notice.
- A version is never `too new` when it drops a [patch](#patches), or when it fixes an advisory that affects the current version. dx reads the advisories that `dx security` uses.
- A set over `--max-prs` prints `skipped: --max-prs=<n> reached`.
- A push refused for workflow files prints `skipped: token cannot push workflow files`.
- Skips do not change the exit code.
- If the token may not create pull requests, the run fails and names the setting "Allow GitHub Actions to create and approve pull requests".

#### Export

`dx check` runs the code of the new versions, so a CI job that can write to the repository should not run it. With `--export=<dir>`, dx applies, checks and commits each set as above, then writes files instead of pushing. The token only needs to read. A later job, with a token that can write and without running the new code, can publish them:

```bash
dx update --pr --export=/tmp/updates
```

- `<dir>/<branch>/changes.patch` is the update as a patch on the base commit, for `git apply --index`.
- `<dir>/<branch>/update.json` holds the `title` and `body` of the pull request, and `merge`: whether `--automerge` allows its merge. dx turns on no auto-merge.
- For a pull request with no updates left, `update.json` only holds `close`, the comment to close it with.

`<dir>` must be an absolute path outside the workspace. Each set prints `exported to <dir>/<branch>`. A set that fails writes no `update.json`. dx writes `update.json` last, so a folder without one is not a whole update: ignore it. When the run is stopped, the sets that finished keep their files.

#### Stale pull requests

After the sets, dx closes open `dx-update/<set>` pull requests on the base branch for whole sets this run covers but that have no updates left. It deletes the branch, comments `dx update: no updates left for this group.` and prints `closed #<n>`. Pull requests from forks are left alone.

| Code | Meaning |
| --- | --- |
| `0` | Every set published, unchanged or closed, or nothing outdated. |
| `1` | A set, a package, a check, a test, a close or a lookup failed, or dx could not parse a manifest or lock. |
| `2` | Usage or scope error, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load. |
| `3` | dx could not read or write a file or start Bazel, for example because of file permissions, could not start `git`, could not download the advisories, or could not reach GitHub. |

#### Patches

In a workspace with `patches/upstream.py`, dx reads the `Upstream:` line of each patch that a `single_version_override` applies to a module it bumps. It runs `//patches:upstream` to look the fixes up. When every fix the line names is merged in the BCR, or is in a release at or below the new version, dx:

- deletes the patch file;
- removes its label from the override's `patches` list, and drops `patches` and `patch_strip` when the list is empty.

Each pull request that bumps a patched module also runs `//patches:update_generated`, before `dx check`. When `//patches:upstream` fails or dx does not find Bazel, dx keeps every patch, reports a failed lookup and exits `1`. When dx cannot start Bazel for another reason, such as file permissions, it does the same and exits `3`.

### Widen or add one package

```sh
dx update --apply crates:anyhow 1.0.100
dx update --apply go:github.com/google/go-cmp 0.7.0
dx update --apply bazel:rules_cc 0.3.0
dx update --apply web:vue 3.5.42
dx update --apply web:left-pad
```

One `set:package` and one version widen that requirement, or declare the package when the set lacks it. A version starts with a digit, or with `v` and a digit, or is a commit SHA. The set is a [dependency set](#dependency-sets) or a built-in: `bazel`, `containers`, `github-actions` or `pins`. Any other set exits `2` and lists the valid names.

- Without `--apply`, it exits `0` when the manifest already declares the version, and `1` with `update drift` (widen) or `update pending` (add).
- A version already declared reports `update_no_change`, writes nothing and exits `0`, also under `--frozen` or `--offline`. `pins` is the exception: `--apply` runs its refresh again, so it finishes an update that was stopped. For a quality tool, a run without `--apply` reports `update drift` while `lock.json` holds another version.
- `github-actions` and `bazel:.bazelversion` cannot add.
- `--apply set:package` with no version declares a missing `cargo`, `npm`, `uv` or `ruby` package at its latest stable version, prints `dx: update_added: ...` and locks it. A package the set already declares stays a plain selector. `--offline` and `--frozen` skip the add.

| Set | Edit |
| --- | --- |
| `bazel` | The `bazel_dep` version and the `version` of its `single_version_override`, keeping patches and the `# floor:` lines. |
| `containers` | The `oci.pull` digest. |
| `github-actions` | A tag resolves to its commit SHA through `api.github.com` (`GH_TOKEN` or `GITHUB_TOKEN` when set). The SHA is written in every workflow that uses the action; a `# v4` comment becomes the tag. A step reused through a YAML anchor is edited once, at the anchor. A workflow that reaches the action through an alias of its `uses:` value, a merge key, or a `uses:` anchored outside a job or step is refused. `--offline` fails a tag with `offline_required`; pass a SHA. |
| `pins` | A `pins.json` that a top-level `<dir>/lang.json` lists: version, URLs, `strip_prefix` and sha256 of every cell. `pins:<path>#<archive>` moves only that `archives` entry. In a file with a `suite`, the version is a snapshot such as `20261221T191031Z`, and every package moves to its file and sha256 in that snapshot. `pins:core/quality/artifacts/pins.json#<tool>` moves one quality tool, then runs `bazel run //core/quality/artifacts:update -- --tool <tool>`, which downloads the tool for every platform and writes `lock.json`. Each download is compared with the publisher's checksum, or else with the SHA-256 that GitHub, or the integrity that npm, lists for the file; a mismatch fails the update. |
| `cabal` | Bound in `build-depends`, then resolves again. |
| `cargo` | Crate in every manifest that declares it, then `dx update --apply <set>`. |
| `composer` | Constraint in `require` or `require-dev` of `composer.json`, keeping the operator, then `composer update <package> --with-all-dependencies --no-install` and the digest refresh. |
| `cpan` | Version on the module's `requires` line of `cpanfile`, keeping the operator, then `carton update <Module>` and the cpan lock step. Versions are decimal (`2.06`, `1.002_003`) or dotted (`v1.0.35`). |
| `go` | `require` line of `go.mod`, then regenerates `go.sum`. If go fails or would change `go.mod`, the widen stays, `go.sum` is untouched, and the report names `dx update --apply <set>`, and `go mod tidy` for a `go.mod` that is out of date. |
| `hex` | Requirement of the `{:name, "<op> x.y.z"}` tuple in `mix.exs`, keeping the operator, then `mix deps.update <package>` with the pinned mix. |
| `julia` | `[compat]` entry in `Project.toml`. See [julia](#julia). |
| `maven` | Literal coordinate in the set's `maven.install`, then `@<set>//:pin`. Use `<set>:<group>:<artifact> <version>`. |
| `npm`, `uv` | `package.json` or `pyproject.toml`, then refreshes the lock. |
| `nuget` | `paket.dependencies` only. Run `paket update`, then `dx update --apply <set>`. |
| `opam` | Constraint in `depends:` of the `.opam` file. See [opam](#opam). |
| `pub` | Constraint in `dependencies` or `dev_dependencies` of `pubspec.yaml`, then the pub lock step with the package upgraded. See [pub](#pub). |
| `ruby` | Literal requirement on the gem's Gemfile line, then the ruby lock step with the gem upgraded. |
| `swiftpm` | `from:` or `exact:` version in `Package.swift`, then `swift package update <package>`. See [swiftpm](#swiftpm). |

A package that is not declared, or whose constraint is not one literal version, is refused unless the set can add it.

A missing package goes into the same manifest in the same shape: a `bazel_dep` after the last one, a `[dependencies]` entry, a `require` line, a `maven.install` coordinate, a `dependencies` entry in `package.json`, a `nuget` line, a `name>=version` requirement in `[project].dependencies` of `pyproject.toml`, or a `gem "name", "~> <major>.<minor>"` line after the last top-level `gem` in the `Gemfile`.

Refresh:

- `cargo`, `go`, `maven`, `npm` and `nuget` refresh through `dx update --apply <set>`. A failed refresh keeps the widen, puts the set's locks back, names the command that failed and the one to run next, and exits `1`. If dx could not start the command, for example because of file permissions, it exits `3`.
- A set whose lock is a `MODULE.bazel.lock` refreshes it with `bazel mod deps --lockfile_mode=update`. When an extension then locks an entry other than `general`, so the lock would differ per host, the run names the extension, keeps the widen, puts the lock back and exits `1`.
- `bazel`, `containers` and `github-actions` refresh nothing, and `pins` refreshes only what the table names. Review the diff and run `bazel build //...`. When the `pins` refresh fails, dx puts `pins.json` and `lock.json` back and exits `1`, or `3` if it could not start Bazel.
- When a widen is pending, a set that needs a refresh fails before widening: `offline_required` under `--offline`, `frozen_locked` under `--frozen`.

Duplicate declarations, a missing or computed version or name, and a `MODULE.bazel` dx cannot parse fail without writing. Without a version or `--pr`, `dx update` never touches a `bazel_dep` or its override.

JSON emits an `add_declared` notice for an insert, an `update_widened` notice per written manifest, and an `update_set_success` notice after the lock refresh.

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | A pending widen without `--apply`, or an operational failure. |
| `2` | Usage or scope error, an unknown set, or an `invalid_config` error for dependency sets in `MODULE.bazel` that dx cannot load. |
| `3` | dx could not read or write a file, or could not start a tool, for example because of file permissions. |

## Dependency Sets

`dx update`, `dx security` and `dx license` read sets from the hubs in the root `MODULE.bazel` and the files it `include()`s.

| Hub | Set name | Manifests | Locks |
|---|---|---|---|
| `crate.from_cargo` of `@rules_rs//rs:extensions.bzl` with `cargo_lock` | `name` | `cargo_toml` and its workspace members | `cargo_lock` |
| `maven.install` with `lock_file` | `name`, default `maven` | `MODULE.bazel` | `lock_file` |
| `npm.npm_translate_lock` with `pnpm_lock` | `name` | `package.json` beside the lock | `pnpm_lock` |
| `uv.project` | `<hub_name>-<pyproject directory name>`, or `<hub_name>` at the workspace root | `pyproject` | `lock` |
| `go_deps.from_file` with `go_mod` | `go` | `go_mod` | `go.sum` beside it |
| `ruby.lock` of `@rules_dx//ruby:extensions.bzl` | `name` | `Gemfile` beside the lock | `lock` and `Gemfile.lock` beside it |
| `composer.lock` of `@rules_dx//php:extensions.bzl` | `name` | `composer.json` beside the lock | `lock` and `composer.lock` beside it |
| `dub.lock` of `@rules_dx//d:extensions.bzl` | `name` | `dub.json` or `dub.sdl` beside the lock | `lock` and `dub.selections.json` beside it |
| `fpm.lock` of `@rules_dx//fortran:extensions.bzl` | `name` | `fpm.toml` beside the lock | `lock` |
| `luarocks.lock` of `@rules_dx//lua:extensions.bzl` | `name` | `*.rockspec` beside the lock | `lock` |
| `zig.lock` of `@rules_dx//zig:extensions.bzl` | `name` | `build.zig.zon` beside the lock | `lock` |
| `cpan.lock` of `@rules_dx//perl:extensions.bzl` | `name` | `cpanfile` beside the lock | `lock` and `cpanfile.snapshot` beside it |
| `hex.lock` of `@rules_dx//elixir:extensions.bzl` | `name` | `mix.exs` beside the lock, or `rebar.config` when there is no `mix.exs` | `lock` and `mix.lock` beside it, or rebar.lock for a rebar.config set |
| `pub.from_lock` of `@rules_dx//dart:extensions.bzl`, `@rules_dart//dart/pub:extensions.bzl`, `@rules_flutter//flutter/pub:extensions.bzl` or `@rules_dx//flutter:extensions.bzl` | `name` | `pubspec.yaml` beside the lock | `pubspec.lock` |
| `julia.from_manifest` of `@rules_dx//julia:extensions.bzl` or `pkg.from_manifest` of `@rules_julia//julia/pkg:extensions.bzl` | `name` | `Project.toml` beside the lockfile | `Manifest.toml` and `Manifest.bazel.json` beside the lockfile |
| `nuget.lock` of `@rules_dx//csharp:extensions.bzl` | `name` | `paket.dependencies` beside the lock | `lock` and `paket.lock` beside it |

The sections below also cover `swiftpm`, `opam`, `cabal`, `ansible` and `bicep` sets.

- Hub arguments must be literal. A computed argument, two sets with one name, or two sets that own one manifest or lock exit `2` before anything runs.
- With no hubs, `dx update` exits `2` with `no dependency sets`.
- With no hubs and no lock file that dx knows, `dx security` and `dx license` have no dependencies to check in the whole workspace (`//...`), so they pass. `dx security` still scans for secrets. If the workspace has such a lock file, or you name another scope, they exit `2` and print an example hub. `MODULE.bazel.lock` does not count.

### npm

```starlark
bazel_dep(name = "aspect_rules_js", version = "3.6.1")

npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(
    name = "web",
    pnpm_lock = "//apps/web:pnpm-lock.yaml",
)

pnpm = use_extension("@aspect_rules_js//npm:extensions.bzl", "pnpm")
use_repo(pnpm, "pnpm")
```

- Hubs without `pnpm_lock` are skipped. The root `MODULE.bazel` must load pnpm as shown.
- `--apply` runs `bazel run @pnpm//:pnpm -- --dir <set directory> install --lockfile-only` and writes that `pnpm-lock.yaml` only. With `set:package` it runs `update <packages> --lockfile-only`.
- A check runs `install --lockfile-only --frozen-lockfile`, writes nothing, and fails, naming the command and its exit code, when the lock is stale. A check with `set:package` is unsupported.
- A check with `--offline` passes `--offline` to pnpm and `--repository_disable_download` to Bazel. `--apply` with `--offline` or `--frozen` fails with `offline_required` or `frozen_locked`.
- User and global `.npmrc` files are ignored. A `.npmrc` in the set directory applies.
- The set is unsupported when `locks` omits `<set directory>/pnpm-lock.yaml`, or when a parent `pnpm-workspace.yaml` makes it a member. A set with its own `pnpm-workspace.yaml` is its own root. A set under a parent whose `packages` is exactly `["."]` is accepted and runs with `--ignore-workspace`.
- `dx license` reports `UNKNOWN` unless `license.toml` has `[[inventory]]` with `set = "npm"`.

### cargo

```starlark
crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(
    name = "crates",
    cargo_lock = "//apps/rs:Cargo.lock",
    cargo_toml = "//apps/rs:Cargo.toml",
)
use_repo(crate, "crates")
```

- Each tag with literal `cargo_lock` and `cargo_toml` is one set. Its manifests are `cargo_toml` and the members its `[workspace]` lists.
- `Cargo.toml` must sit beside `Cargo.lock`. The tag must be imported with `use_repo`, renamed or not, or the set is unsupported (exit `1`).
- `--apply` runs `bazel run @rules_dx//rust:cargo -- update --manifest-path <set directory>/Cargo.toml` and writes that `Cargo.lock`. With `set:package` it runs `update -p <package>` for each package.
- A check runs `bazel fetch --repo=@<visible hub name>` and writes nothing. A `Cargo.lock` that no longer matches its manifests fails with `` `bazel fetch` exited <code> ``. A check with a package is unsupported.
- `--apply` with `--offline` or `--frozen` fails with `offline_required` or `frozen_locked`.
- Bazel evaluates every `crate.from_cargo` hub together, so one stale hub fails the check of every cargo set. Update the stale set first.
- `dx security` matches `Cargo.lock` crates against the `cargo` advisories. `dx license` reads each crate's own license. A path or git crate can need `[[inventory]]` with `set = "cargo"`.

### maven

```starlark
maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(
    artifacts = ["com.google.guava:guava:33.4.0-jre"],
    known_contributing_modules = ["protobuf"],
    lock_file = "//third_party:maven_install.json",
)
use_repo(maven, "maven")
```

- Needs rules_jvm_external 7.1 or later and a `use_repo` entry without a rename. Several sets share `MODULE.bazel` as manifest.
- `@maven` holds what you list plus the few artifacts protobuf adds to it. `known_contributing_modules` silences the warning about protobuf's.
- `dx generate --apply` creates what the lock needs: `third_party/BUILD.bazel` when it is missing, the lock pinned with `bazel run @maven//:pin` when it is missing or empty, and `# gazelle:dx_external maven third_party/maven_install.json maven` in the root `BUILD.bazel`. A lock at the root needs no directive. With a renamed `use_repo` it only prints what to add.
- `--apply` runs `bazel run @<repository>//:pin` with `RULES_JVM_EXTERNAL_REPIN=1`. A check runs `bazel fetch --repo=@<repository>`; a stale lock fails with `` `bazel fetch` exited <code> ``.
- A check is unsupported when `fail_if_repin_required` is `False` or computed, the lock is empty or lacks `__INPUT_ARTIFACTS_HASH` and `__RESOLVED_ARTIFACTS_HASH`, or the host sets `REPIN` or `RULES_JVM_EXTERNAL_REPIN`.
- Host `COURSIER_MIRRORS`, `COURSIER_REPOSITORIES`, `COURSIER_CREDENTIALS`, `COURSIER_CONFIG_DIR` and `SCALA_CLI_CONFIG` are refused.
- A set takes no `set:package` for update or check. Widen with `dx update <set>:<group>:<artifact> <version>`.
- `--outdated` compares the version in the lock, not the one in `MODULE.bazel`.
- A set whose manifest is a `libs.versions.toml` version catalog and whose lock has no `__INPUT_ARTIFACTS_HASH` runs the maven lock step instead. `--apply` resolves the versions the catalog names and rewrites `maven_install.json`. A check runs the lock step with `--check` and fails when the lock was not written for the current catalog. To move one artifact, edit its version in the catalog; `set:package` is refused. `--offline` fails with `offline_required`, and `--apply --frozen` with `frozen_locked`.
- `dx security` matches the lock's `artifacts` against the `maven` advisories. `dx license` needs `[[inventory]]` with `set = "maven"`.

### nuget

```starlark
nuget = use_extension("@rules_dx//csharp:extensions.bzl", "nuget")
nuget.lock(
    name = "nuget",
    lock = "//third_party/dotnet:nuget.lock.json",
)
use_repo(nuget, "nuget")
```

- The manifest is `paket.dependencies` beside the lock. The locks are `nuget.lock.json` and the `paket.lock` beside it.
- `dx update --apply <set>` runs the pinned paket resolver, which writes both locks. `dx update` runs it in check mode.
- `--apply --frozen` fails with `frozen_locked` and `--offline` fails with `offline_required`. A set takes no `set:package` for update.
- `dx security` matches `paket.lock` against the `nuget` advisories. `dx license` needs `[[inventory]]` with `set = "nuget"`.

### uv

dx runs the uv version that rules_dx pins for `@dx_tools//:uv` and the pinned Python interpreter.

- `DX_UV_BIN` and `DX_UV_PYTHON` take absolute paths to override them. Otherwise dx resolves `@dx_tools//:uv` and `@rules_dx//python:interpreter` through Bazel.
- A relative path is rejected, `PATH` is never searched, and a uv whose `uv --version` does not report the pinned version is rejected. With no usable tool, the set fails with `backend_unavailable` and the run exits `1`.

```sh
export "$(dx tool_resolve --label @dx_tools//:uv --var DX_UV_BIN --print)"
export "$(dx tool_resolve --label @rules_dx//python:interpreter --var DX_UV_PYTHON --print)"
```

- `--apply` runs `uv lock` in the set directory and writes that lock only. A check runs `uv lock --check` and fails with `` `uv lock` exited 1 `` when stale.
- Both pass `--no-config --no-cache --no-python-downloads --python <DX_UV_PYTHON>` with an empty environment, so `HOME`, `XDG_CONFIG_HOME`, `UV_*` and user `uv.toml` are ignored. A check with `--offline` adds `--offline`; a lock that needs a download fails with `` `uv lock` exited 1 ``, the same exit as a stale lock.
- A `uv.toml` in the set directory or a parent inside the workspace makes the set unsupported. A `[tool.uv]` key other than `sources`, `workspace`, `dev-dependencies`, `default-groups`, `conflicts`, `package`, `managed`, `override-dependencies` or `constraint-dependencies` also makes the set unsupported.
- `set:package` without a version is unsupported: the set refreshes as a whole.
- `dx security` matches every `uv.lock` package against the `pypi` advisories with PEP 440 versions and PEP 503 names. Workspace members are skipped. Packages from git, path, url, directory or a registry other than pypi.org are unassessed and the run exits `1`. A `security.toml` exception uses `set = "<name>"` and a PEP 440 `versions` range.

### go

```starlark
go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//third_party/go:go.mod")
```

- The `go.mod` must parse and have no local-path `replace`. A root `MODULE.bazel` that mentions `go_env` makes the set unsupported.
- dx copies `go.mod` and `go.sum` to a scratch directory and runs `bazel run @rules_dx//go/private/tools:go -- -C <scratch>/out mod download all` with `GOENV=off`, `GOWORK=off`, `GOTOOLCHAIN=local`, `GOFLAGS=-modcacherw` and an empty module cache. The Go SDK that rules_go registers must be 1.20 or newer, for `go -C`. It never edits `go.mod`; a changed `go.mod` fails the set.
- A check compares the generated `go.sum` with the committed one. `--apply` writes `go.sum` when the bytes differ. Entries are added, never pruned; prune with `go mod tidy`.
- It uses Go's public proxy and checksum database. Private modules are unsupported. A host `GOPROXY`, `GOPRIVATE`, `GONOPROXY`, `GONOSUMDB`, `GONOSUMCHECK`, `GOSUMDB`, `GOINSECURE`, `GOVCS` or `GOAUTH` makes the set unsupported.
- `--offline` fails with `offline_required` in both modes. `--apply --frozen` fails with `frozen_locked`; a check with `--frozen` runs.
- A set takes no `set:package` without a version. Edit the `require` in `go.mod` and run `dx update --apply <set>`, or run `dx update <set>:<module> <version>`.
- `dx security` matches `go.mod` requirements against the `go` advisories.

### ruby

```starlark
ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
ruby.lock(
    name = "gems",
    lock = "//apps/rb:ruby.lock.json",
)
use_repo(ruby, "gems")
```

- `dx update` runs the pinned Ruby resolver in check mode: current, or failed when stale.
- `dx update --apply <set>` runs the pinned Ruby resolver, which rewrites the lock. `<set>:<gem>` upgrades each named gem. A check with `<set>:<gem>` is refused.
- `--offline` and `--frozen` are refused.
- `dx security` matches `Gemfile.lock` against the `rubygems` advisories. `dx license` needs `[[inventory]]` with `set = "ruby"`.

### julia

```starlark
julia = use_extension("@rules_dx//julia:extensions.bzl", "julia")
julia.from_manifest(
    name = "julia_app_pkgs",
    lockfile = "//julia/app:Manifest.bazel.json",
)
use_repo(julia, "julia_app_pkgs")
```

- `dx update <set>:<Package> <version>` sets the package's `[compat]` entry in `Project.toml`, keeping a leading `=` or `~`, and adds the entry when it is absent. A package not in `[deps]`, or an entry that lists several ranges, is refused. `--apply` then runs `Pkg.update` and the set's `julia_pkg_resolve`.
- `dx security` reads the versioned packages of `Manifest.toml` (format 2.0, stdlibs skipped) and matches them against the `Julia` advisories.
- The layout check needs both locks to name the same versions.

### composer

```starlark
composer = use_extension("@rules_dx//php:extensions.bzl", "composer")
composer.lock(
    name = "php_deps",
    lock = "//apps/php:composer.lock.json",
)
use_repo(composer, "php_deps")
```

- `composer.json` must sit beside `composer.lock.json`.
- `dx update <set>:<vendor/name> <version>` edits the constraint in `composer.json` and runs the pinned Composer resolver, which rewrites `composer.lock.json` and `composer.lock`.
- `dx security` matches `composer.lock` against the `packagist` advisories.

### cpan

```starlark
cpan = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
cpan.lock(
    name = "perl_app_cpan",
    lock = "//perl/app/third_party:cpan.lock.json",
)
use_repo(cpan, "perl_app_cpan")
```

- The `cpanfile` and `cpanfile.snapshot` sit beside `cpan.lock.json`. The distributions of the snapshot and the lock must match, or the check fails.
- `dx update --apply <set>` runs the pinned cpan resolver, which rewrites `cpan.lock.json` from `cpanfile.snapshot`. It does not move versions.
- A check runs `carton install --deployment` in the set's directory through the pinned carton, with carton's `local/` tree outside the workspace. `--offline` fails with `offline_required`. A check takes no `set:package`.
- `dx update <set>:<Module> --apply` runs `carton update <Module>`, then the pinned cpan resolver, so the snapshot and `cpan.lock.json` change together. `--offline` and `--frozen` fail with `offline_required` and `frozen_locked`.
- `dx update <set>:<Module> <version> --apply` first rewrites the version on the module's `requires` line, keeping the operator, then refreshes as above.
- `dx security` matches the distributions of `cpanfile.snapshot` against the `cpan` advisories from the CPANSA release JSON.

### pub

- The pub lock step runs `dart pub` of the pinned Dart SDK and writes `pubspec.lock` with a `# dx inputs sha256:` line for `pubspec.yaml`.
- `dx update --apply <set>` runs the lock step with `dart pub upgrade` for every package. `dx update --apply <set>:<package>` upgrades only that package. `--offline` and `--frozen` fail with `offline_required` and `frozen_locked`.
- A check runs the lock step with `--check` and fails when `pubspec.lock` was not written for the current `pubspec.yaml`. A check takes no `set:package`. `--offline` fails with `offline_required`.
- A set whose `pubspec.yaml` has `sdk: flutter` runs `pub` of the pinned Flutter SDK instead: `--apply` runs `pub upgrade [<package>]`, and a check runs `pub get` that fails when `pubspec.lock` would change, offline when you pass `--offline`.
- `dx update <set>:<package> <version>` rewrites the package's constraint in `dependencies` or `dev_dependencies` of `pubspec.yaml`, keeping the `^`, exact or `>=` form, then upgrades the package as above. A package that is not declared there, or is declared as a map such as `sdk: flutter`, is refused.
- `dx security` reads the hosted packages of `pubspec.lock` and matches them against the `Pub` advisories.

### luarocks

- No advisory source covers LuaRocks, so `dx security` needs an [`[[uncovered]]`](#securitytoml) entry for the set.
- `dx update --apply <set>` runs the pinned luarocks resolver, which resolves the `dependencies` of the `*.rockspec` from luarocks.org and rewrites `luarocks.lock.json`. `dx update` runs it in check mode.

### dub

```starlark
dub = use_extension("@rules_dx//d:extensions.bzl", "dub")
dub.lock(
    name = "dub_deps",
    lock = "//d:dub.lock.json",
)
use_repo(dub, "dub_deps")
```

- `dub.json` must sit beside `dub.lock.json`.
- `dx update --apply <set>` runs the pinned dub resolver, which resolves `dub.json` against `code.dlang.org`, downloads each archive and rewrites `dub.lock.json` and `dub.selections.json`. `dx update` runs it in check mode. `<set>:<package>` is refused.
- No advisory source covers dub, so `dx security` needs an [`[[uncovered]]`](#securitytoml) entry for the set.

### fpm

```starlark
fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
fpm.lock(
    name = "fpm_deps",
    lock = "//f:fpm.lock.json",
)
use_repo(fpm, "fpm_deps")
```

- `fpm.toml` must sit beside `fpm.lock.json`.
- `dx update --apply <set>` runs the pinned fpm resolver, which resolves the git dependencies of `fpm.toml` and of every archive they name and rewrites `fpm.lock.json`. `dx update` runs it in check mode. It updates the whole set; `<set>:<package>` is refused, and `dx update --outdated` checks no registry.
- No advisory source covers fpm, so `dx security` needs an [`[[uncovered]]`](#securitytoml) entry for the set.

### zig

With `zig.lock.json` beside the root `build.zig.zon`, `dx generate --apply` adds this:

```starlark
zig = use_extension("@rules_dx//zig:extensions.bzl", "zig")
zig.lock(
    name = "zig",
    lock = "//:zig.lock.json",
)
use_repo(zig, "zig")
```

- `zig.lock.json` is `lock`; `build.zig.zon` is the manifest and must sit beside it. Each `.url` dependency needs an `https://` archive URL and a `.hash`. `.path` dependencies are skipped.
- `dx update --apply <set>` runs the pinned Zig resolver, which downloads each new or changed archive and rewrites `zig.lock.json`. `dx update` runs it in check mode. It does not move versions, `<set>:<package>` is refused, and `dx update --outdated` checks no registry.
- `dx security` has no advisory source for zig.

### opam

An opam set comes from a `<name>.opam` file with a `<name>.opam.locked` file beside it.

- `dx security`, `dx license` and `dx update` fail and name the `.opam.locked` file when it is missing.
- `dx security`, `dx license` and `dx update --apply <set>` fail when it has merge conflict markers. Resolve the conflict, then run `dx update --apply <set>`.
- `dx update --apply <set>` runs the pinned opam resolver, which rewrites `opam.lock.json` from the `*.opam.locked` files. It does not move versions.
- `dx update <set>:<package> <version>` edits the one literal version constraint of the package in `depends:` of the `.opam` file. It keeps the operator and the filters (`{>= "1.1.0" & with-test}`). It refuses a package that `depends:` does not list, one without a constraint, and one with two constraints. The version starts with a digit and may hold `.`, `+`, `-`, `~` and `_`, such as `1.3.0` or `0.9.0~rc1`.
- With a package, `--apply` then runs `opam upgrade <package>` and `opam lock` from the pinned opam and the opam-repository snapshot. It fails with `offline_required` under `--offline` and `frozen_locked` under `--frozen`.

### swiftpm

A swiftpm set comes from a `swiftpm.lock` tag in `MODULE.bazel` and is named after it. Its manifest is `Package.swift` beside the lock file. Its locks are `Package.resolved` and the lock file.

- `dx update <set>` resolves `Package.swift` with the managed Swift in a copy and compares the result with `Package.resolved`.
- `dx update --apply <set>:<package> <version>` edits the `from:` or `exact:` version of the package, then runs `swift package update <package>`. The package is named by its identity: the last segment of its URL, without `.git`. A package that is not declared, or is pinned by `branch:`, `revision:` or `path:`, is refused.
- `dx security` matches `Package.resolved` against the `swifturl` advisories.

### hex

- A hex set reads `mix.exs` and `mix.lock`, or `rebar.config` and `rebar.lock`, in the directory of the `hex.lock` `lock` label. `hex.lock.json` is built from them.
- `dx update <set>` checks `mix.lock` with `mix deps.get`, then checks that `hex.lock.json` matches it. `dx update --apply <set>` runs `mix deps.update --all`, then rebuilds `hex.lock.json` with the hex lock step. Both use the pinned mix. A rebar set runs `rebar3 lock` and `rebar3 upgrade --all` instead.
- `dx update <set>:<package> <version>` edits the requirement in the `deps` of `mix.exs`, keeping the operator, then runs `mix deps.update <package>`.

### cabal

```starlark
cabal = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
cabal.lock(
    name = "hackage",
    lock = "//third_party:cabal.lock.json",
)
use_repo(cabal, "hackage")
```

- The manifest is `cabal.project` beside the lock. The locks are `cabal.lock.json` and the `cabal.project.freeze` beside it.
- One lock covers every platform that has a GHC. A platform that the packages do not support is left out, and the lock step says so.
- A check runs the cabal lock step with `--check`. `--apply` runs it and keeps both lock files in step. `--offline` fails with `offline_required`; `--apply --frozen` fails with `frozen_locked`.
- A set takes no `set:package` without a version. `dx update <set>:<package> <version> --apply` rewrites the bound in `build-depends` first, then resolves again.
- `dx security` matches the `any.<name> ==<version>` pins of `cabal.project.freeze` against the `hackage` advisories. Flags and `installed` boot packages are skipped.
- A `stack.yaml.lock` next to `cabal.project` joins the set's locks. `dx security` also reads the `hackage:` entries it completes under `packages:`.

### ansible

```starlark
ansible = use_extension("@rules_dx//ansible:extensions.bzl", "ansible")
ansible.lock(
    name = "ansible_collections",
    lock = "//:ansible.lock.json",
)
use_repo(ansible, "ansible_collections")
```

- `ansible.lock.json` is `lock`; `requirements.yml` is the manifest and must sit beside it. Each `collections` entry needs a `namespace.collection` `name` and an exact `version`. dx does not resolve collection dependencies, so list them too.
- `dx update --apply <set>` runs the pinned Galaxy resolver, which downloads each Galaxy archive and rewrites `ansible.lock.json`. `dx update` runs it in check mode. It does not move versions, and `<set>:<namespace.collection>` is refused. `--offline` fails with `offline_required`; `--apply --frozen` fails with `frozen_locked`.
- `dx security` has no advisory source for ansible.

### bicep

```starlark
bicep = use_extension("@rules_dx//bicep:extensions.bzl", "bicep")
bicep.lock(
    name = "bicep",
    lock = "//infra:bicep.lock.json",
)
use_repo(bicep, "bicep")
```

- The manifests are the `*.bicep` files beside `bicep.lock.json`. Each `br:HOST/PATH:TAG` or `br/public:PATH:TAG` module reference is locked to its manifest and layer sha256. One module takes one tag per set. A check runs the lock step with `--check` and fails when the lock is stale.
- To move a module, edit the tag in the `.bicep` file and run `dx generate --apply` or `dx update --apply <set>`. dx never picks a registry tag.
- A locked module is `@<set>//HOST/PATH`, for example `@bicep//mcr.microsoft.com/bicep/avm/res/storage/storage-account`.
- `dx security` has no advisory source for bicep.
