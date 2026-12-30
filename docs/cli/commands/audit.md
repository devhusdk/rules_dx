# `dx security` and `dx license`

Use `dx security` to find leaked secrets and dependencies with known vulnerabilities, and `dx license` to find dependencies whose license you don't allow.

```sh
dx security
dx license
dx security --offline --fail-on warning
dx security --report sarif=security.sarif //apps/web/...
dx license --fail-on error //...
```

Each finding is one line with the file, the package and the rule. Fix a vulnerable dependency with [`dx update`](update.md). Once you have reviewed a finding, you can [accept it](#accept-a-finding) with a reason and an end date. In a new project `dx license` usually fails: see [the first run](#the-first-run-fails).

Both commands read your [dependency sets](dependency-sets.md), meaning each lock file and the manifests it locks. They change nothing in your repo unless you pass `--accept`. `dx generate --apply` also writes `<set>.security` and `<set>.license` targets, so `bazel run //:crates.security` runs `dx security crates`.

## Usage

```text
dx security [--here] [--offline] [--fail-on info|warning|error] [--report sarif=<dest>] [--accept <advisory>[:<package>]|package:<set>:<package>:<source>[:<revision>] --reason <text> --expires <YYYY-MM-DD>] [scope...] [-- bazel-options...]
dx license  [--here] [--offline] [--fail-on info|warning|error] [--report sarif=<dest>] [--accept <package> --reason <text> --expires <YYYY-MM-DD>] [scope...]
```

## Flags

| Flag                                                                                   | What it does                                                                                   |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `--here`                                                                               | Uses the current directory tree. Not with scopes.                                              |
| `--offline`                                                                            | No network. `dx security` uses the [advisory data](#advisory-data) on disk.                    |
| `--fail-on info\|warning\|error`                                                       | Fails on findings at this severity or above. Default `warning`.                                |
| `--report sarif=<dest>`                                                                | Writes SARIF, the format code hosts read. Repeatable. `-` is stdout.                           |
| `--accept <finding>`                                                                   | Adds an exception instead of reporting. Repeatable. See [Accept a finding](#accept-a-finding). |
| `--reason <text>`                                                                      | Why the finding is allowed. Needs `--accept`.                                                  |
| `--expires <YYYY-MM-DD>`                                                               | When to review the exception again. Needs `--accept`.                                          |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                         |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                        |

`--fail-on` and `--report` don't combine with `--accept`. `dx security` passes options after `--` to the [container image](#container-images) build. `dx license` exits `2` with them.

## Scopes

A scope is a dependency set name, a lock file, a file, a folder or a target. With no scope, both commands run `//...`. See [Scope Defaults](scope-defaults.md).

```sh
dx security //apps/web:server   # the lock files this target uses
dx security apps/web            # the lock files the targets in this folder use
dx security npm                 # one dependency set
```

| Scope                                                                                    | Lock files dx checks                                |
| ---------------------------------------------------------------------------------------- | --------------------------------------------------- |
| None, `//...` or `MODULE.bazel`                                                          | Every dependency set                                |
| `MODULE.bazel.lock`                                                                      | None. dx checks the [Bazel modules](#bazel-modules) |
| A dependency set name, such as `npm`                                                     | That set                                            |
| A lock file or manifest of a set, such as `apps/rs/Cargo.lock` or `//apps/rs:Cargo.lock` | The set that owns the file                          |
| A target, such as `//apps/web:server`                                                    | The sets the target and its dependencies use        |
| Any other file, such as `apps/web/server.ts`                                             | The sets used by the targets that own the file      |
| A folder, such as `apps/web` or `//apps/web/...`                                         | The sets used by the targets in the folder          |

- Both commands check whole sets, so `npm:react` exits `2`.
- Images are scanned only for targets and folders you pass, or `//...`.
- Anything dx can't check is named as [not checked](#package-lists): a folder or target with no lock file, a set in the folder that no target uses, a [`# dx:exclude`](config.md#leave-out-a-folder) folder under a folder you passed, a Go module or lock extension outside your sets, or an external repository Bazel has not downloaded. Add a set name as a scope to check it anyway.
- To check a lock file that only a toolchain uses, pass its set name or run `//...`.
- If a package needs a download first, the command fails and prints the `dx fetch` command to run.
- A scope that matches no target exits `2`, unless another scope in the same command matches.
- With no dependency set in `MODULE.bazel`, a run passes only if `MODULE.bazel` uses no [package list](#package-lists).

## Package lists

Both commands also search the whole workspace for package lists that belong to no dependency set: lock files and manifests of the ecosystems in [Dependency Sets](dependency-sets.md), plus files such as `package-lock.json`, `yarn.lock`, `poetry.lock`, `requirements*.txt`, `*.cabal` or `vcpkg.json`.

| Package list                                  | Result                                       |
| --------------------------------------------- | -------------------------------------------- |
| Used by `MODULE.bazel`, has advisories        | Finding `unowned-lock` or `unowned-manifest` |
| Used, but the file is missing                 | The run fails                                |
| Used, any other ecosystem without advisories  | Named as not checked                         |
| Not used by `MODULE.bazel`                    | Named as not checked                         |
| A Maven, Cargo or npm hub without a lock file | Finding `unlocked-hub`                       |

"Used" means `MODULE.bazel`, or a file it includes, names the file with a label such as `//app:requirements.txt`, or with a plain path to a file that exists. Write it as a label if you want an error when the file is missing.

To fix a finding, give the file a dependency set, or set the hub attribute the message names. You can't accept these findings. They are warnings in `dx security` (`vuln`) and errors in `dx license` (`license`).

A run with something not checked still passes, but doesn't say `clean`:

```text
audit security: no findings; not checked: dub, 2 packages; not used by MODULE.bazel: tools/Cargo.lock (cargo), e2e (its own module, run dx there)
```

`-v` and JSON output name every file. For npm, dx reads only `pnpm-lock.yaml`. For a `package-lock.json` or similar, the message gives the steps (`pnpm import`, then `dx generate --apply`) or tells you to [add the set yourself](dependency-sets.md#npm). The search skips git-ignored files, `node_modules` and `# dx:exclude` folders unless `MODULE.bazel` uses the file. It doesn't know `pom.xml`, `build.gradle`, `.csproj`, `Pipfile`, `Chart.yaml` or `*.tf` files.

## Output

Text prints one line per finding, then a summary. A failed run also prints `dx: <code>: <message>` on stderr. `--quiet` hides the summary unless something was not checked.

```text
<path>: <severity>: <message> [<rule>]
```

With `-o json` you get `command_started`, the events below and `command_finished`. Each finding is a `diagnostic` event with `tool`, `rule`, `path`, `severity` and `message`.

| Finding             | `tool`     | `rule`                               | `package`                    |
| ------------------- | ---------- | ------------------------------------ | ---------------------------- |
| Vulnerability       | `vuln`     | `vuln/<advisory>`                    | `name`, `version`, `fixed`   |
| Image vulnerability | `trivy`    | `trivy/<advisory>`                   |                              |
| License             | `license`  | `license/<license>`                  | `name`, `version`, `license` |
| Secret              | `gitleaks` | Gitleaks id, e.g. `aws-access-token` |                              |

An accepted finding emits an `audit_accepted` notice and each report a `report` event. A clean run emits `audit_security_clean` or `audit_license_clean`, or `audit_not_checked` when something was skipped. A failed run emits an `error`, usually `audit_failed`.

## Reports

`dx security` and `dx license` write `sarif`. For a list of the packages in
something you ship, build its
[`.sbom` target](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#sbom).

A relative destination is relative to the workspace root, and its parent directory must exist. A failed write keeps the old file and exits `1`.

## Exit codes

| Code | Meaning                                                                                                                                                                                                                                                                                                        |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                                                                                                                                                                                                                       |
| `1`  | A finding at or above `--fail-on`, an unassessed package or missing advisory data, a used [package list](#package-lists) dx can't check, a bad, expired or unmatched entry in `security.toml` or `license.toml`, a `security.toml`, `license.toml` or `Cargo.toml` dx can't read or parse, or another failure. |
| `2`  | Usage error, a scope that matches no target, a scope whose packages Bazel cannot load, a file no target owns, [no dependency set](#scopes) where one is needed, an `--accept` that matches no finding, or `invalid_config` for dependency sets dx can't load.                                                  |
| `36` | dx could not read `MODULE.bazel` or a directory it searches, or `--accept` could not read or write `security.toml` or `license.toml`.                                                                                                                                                                          |

## Vulnerabilities

`dx security` matches each lock file against the current advisories of its ecosystem.

- `cargo`, `go`, `maven`, `npm`, `nuget`, `pypi` (`uv` sets), `rubygems` (`ruby` sets) and the families named in [Dependency Sets](dependency-sets.md) have advisory data.
- A `deno.lock` is checked for its `npm` packages. Its `jsr` packages have no advisory data, so the run names them as not checked.
- `ansible`, `bicep`, `dub`, `fpm`, `luarocks` and `powershell` have none. The run passes, names them as not checked and doesn't say `clean`.
- Each advisory is a `vulnerability`, `unsound`, `unmaintained`, `notice` or `yanked`. Every kind fails the run unless `fail_on` in `security.toml` says otherwise.
- Databases often publish one vulnerability under several IDs, such as a `GHSA` and a `PYSEC`. These are one finding with the rated severity, listed as `GHSA-... (also CVE-..., PYSEC-...; severity ...)`. You can accept it by any of those IDs.
- Critical, high and unscored advisories are errors, medium and moderate are warnings, low is info.
- A stale, missing or unreadable lock file, or one with merge conflict markers, fails the run. For a stale lock, run `dx generate --apply`. A `pubspec.lock` or Maven lock that `dx` has not written yet records no inputs, so it is assessed as it is.
- A package dx can't assess (unparsable version, or not from a public registry) makes the run exit `1`. See [Packages outside a registry](#packages-outside-a-registry). Directories inside the workspace are skipped.

### Bazel modules

Both commands also check the modules in `MODULE.bazel.lock`, which is where C and C++ libraries such as `zlib` and `curl` come from. This happens with no scope, `//...`, `MODULE.bazel` or `MODULE.bazel.lock`, and needs no dependency set.

In a distributed run, `dx license` judges a module as distributed only when a target depends on it. It takes the dependencies of `//...`, without the `[distribution] internal` patterns, excluded folders and the `dx` command targets, and leaves out build tools (`--notool_deps`). Every other module, such as a build tool or a toolchain, is judged as internal, so only `blocked` licenses fail there. The `license/internal-modules` note lists them with their licenses. A Python or Java runtime that a toolchain adds to your binary counts as a toolchain.

`bazel cquery` gives the dependencies on your platform. `bazel query` adds those behind every `select()` branch, so a library that only your Windows build links is judged too. It doesn't look inside external repositories that aren't Bazel modules, such as pip or crate packages. A module that only such a package links, and only on another platform, is judged as internal. If either query fails, `dx license` fails too.

If `MODULE.bazel` declares a `bazel_dep` but there is no `MODULE.bazel.lock`, or the lock lists no registry files, the run names Bazel modules as not checked and isn't `clean`. Run `bazel mod deps --lockfile_mode=update` to make the lock.

```text
MODULE.bazel.lock: warning: curl@8.8.0.bcr.3 vulnerable to CVE-2024-6197 (severity Medium; fixed in 8.9.0) [vuln/CVE-2024-6197]
```

`dx security` asks [OSV](https://osv.dev) about each module's source tag or commit, and does the same for `zig` packages. A module it can't match is named as not checked, with the reason. A module that patches its source may still be reported after the patch fixed the problem. Check the patch, then accept the finding:

```sh
dx security --accept CVE-2024-6197:curl --reason "Fixed by our patch." --expires 2027-03-01
```

`dx license` reads each module's `LICENSE` or `COPYING` file, or the license its `BUILD` files declare. A stated choice such as `MIT OR GPL-2.0-only` needs one allowed license. Several license files without a stated choice need all of them. A module is `UNKNOWN` when dx can't tell (it never guesses, including which later versions a GPL-family text allows). Look up the license, then accept the finding or add an [`[[inventory]]`](#licensetoml) entry, which also overrides what dx reads:

```toml
[[inventory]]
package = "zstd"
family = "bazel"
license = "BSD-3-Clause"
versions = "1.5.7.bcr.3"
text_present = true
```

Toolchain repositories that a module extension generates once per platform, such as `python_3_11_x86_64-unknown-linux-gnu`, are one entry per release, named without the platform (`python_3_11`). Declare the license once, under that name.

### Packages outside a registry

A package from Git, a URL, a local archive, a private registry or a directory outside the workspace has no advisories, so it is unassessed:

```text
audit security: incomplete assessment: http in app comes from the Git repository https://github.com/dart-lang/http.git at 4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e
```

Switch to a public release, or review it and accept it until a date you choose. The message ends with the command to copy:

```sh
dx security --accept 'package:app:http:https://github.com/dart-lang/http.git:4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e' --reason "Reviewed at the pinned commit." --expires 2027-03-01
```

The [`[[exception]]`](#securitytoml) holds only for that source and revision. Review again after an update, and remove an entry that no longer matches or the run fails. For private hosts the message shows a hash in place of the path, and never prints a user, password or query.

### Registry mirrors

A package from any registry other than the public one is unassessed, as is one that could come from either. If your registry only mirrors the public one, list it at the top of `security.toml`:

```toml
registry_mirrors = ["https://nexus.example.com/repository/pypi-proxy"]
```

An entry covers its URL and everything below it. Don't include a user, query or fragment. List only the mirror path if the host also serves your own packages. Remove a URL that no longer matches anything, or a whole-workspace run fails.

`pnpm-lock.yaml` and `go.mod` name no registry, so dx reads it from your project: `.npmrc` and `pnpm-workspace.yaml` for [`npm`](dependency-sets.md#npm), `.npmrc` for [`deno`](dependency-sets.md#deno) when the lock names no tarball, `go_deps.config` and `.bazelrc` for [`go`](dependency-sets.md#go). Without a setting it assumes the public registry. It doesn't read your own `.npmrc`, environment or `go env -w`, so put private registries (and `GOPRIVATE`) in the project, or they can look clean.

### Yanked versions

Locked cargo crates and `uv` packages that their authors have yanked are `yanked` findings. Other ecosystems have no yanked data.

## Secrets

`dx security` scans the workspace for passwords, keys and tokens with the pinned Gitleaks. Git-ignored files and `# dx:exclude` folders are skipped.

- A root `.gitleaks.toml` must set `useDefault = true` under `[extend]`, and allowlists go in `[[allowlists]]`, each with a `description`. `[allowlist]` is refused. `.gitleaksignore` does nothing.
- `DX_GITLEAKS_BIN` (absolute path) runs another copy. If the tool can't be downloaded, the run fails with `secrets auditor unavailable`.

```sh
export "$(dx tool_resolve --label @rules_dx//core/quality/artifacts:gitleaks --var DX_GITLEAKS_BIN --print)"
```

## Container images

When the scope holds `oci_deploy` targets, `dx security` builds each image and scans it with trivy.

```text
image //app:image: 0 critical, 2 high, 0 medium, 0 low, 0 unscored
```

- Set `DX_TRIVY_BIN` to use another trivy.
- Severities work as for [lock file advisories](#vulnerabilities). To accept a finding, use an `[[exception]]` with `scanner = "oci"` or a `path` label pattern that matches the target.
- Images in `# dx:exclude` folders are scanned only when you pass them.
- Options after `--` go to the image build, such as `dx security -- --config=ci`.

## `security.toml`

`security.toml` in the workspace root exempts findings. Every key is in the [config reference](config.md#securitytoml).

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

- An advisory exception needs `advisory`, `package`, `versions`, `reason`, `expires` and one of `set`, `path` or `scanner`. `path` and `scanner` are for [image](#container-images) and [lint](quality.md) findings.
- An exception for a [package outside a registry](#packages-outside-a-registry) needs `set`, `package`, `source`, `reason`, `expires`, and `revision` if the message names one.
- Expired entries, entries that match nothing and unknown `set` names fail the run. Errors print as `<file>:<line>: <entry>: <problem>`.

For editor checks, add this line at the top, run `dx generate` and commit the schema:

```toml
#:schema ./.dx/schema/security.schema.json
```

Expiry uses today's UTC date. `DX_AUDIT_TODAY=YYYY-MM-DD` pins it.

## `license.toml`

Without a `license.toml`, `dx license` assumes you ship your software to others. Then only permissive licenses pass (those the [Blue Oak Council list](https://blueoakcouncil.org/list) rates Model, Gold, Silver or Bronze, such as MIT, Apache-2.0, BSD and ISC, and Perl's `Artistic-1.0-Perl`). Every license finding is an error. A list you set replaces the built-in one, and your `blocked`, `deny` and `review` lists win over built-in permissive ones. Every key is in the [config reference](config.md#licensetoml).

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

- A family is the kind of a set, such as `npm` or `ruby`, not its name. Bazel modules are `bazel`.
- A license id may be in only one list. To move an id, also set the list it was in.
- `[distribution] internal` takes label patterns (`//...`, `//pkg/...`, `//pkg:all` or one label). An internal run fails only on `blocked`, and only when the patterns cover every scope.
- When distributed, `MIT`, `Apache-2.0` and the BSD licenses need their text, or you get `license/missing-notice-text`. `--accept` doesn't cover it: add the text to an `[[inventory]]` entry, or write the `[[exception]]` yourself.
- `dx license` reads licenses for cargo crates, npm packages, Bazel modules, Composer packages, Ruby gems and CPAN distributions. The `npm` packages of a `deno.lock` count as npm packages, and its `jsr` packages are named as not checked. An npm license comes from the fetched tarball, or from the registry when the tarball isn't on disk (not with `--offline`). Gem and CPAN licenses, and the license texts of gems and Composer and CPAN packages, come from the fetched archives. A gem whose archive isn't on disk takes its license from the gem server in `Gemfile.lock` (not with `--offline`). Everything else needs `[[inventory]]` (`package`, `family`, `license`, `versions`), or it is `UNKNOWN`. `versions = "*"` matches every version. In `ansible`, `bazel`, `bicep`, `dub`, `fpm`, `luarocks`, `powershell` and `zig` it is one exact version or `*`.
- A `LICENSE`, `LICENCE`, `COPYING` or `UNLICENSE` file in a fetched cargo crate or npm tarball counts as the text. A tarball Bazel didn't fetch, such as a binary for another platform, can't be checked.
- `text_present = true` says the text ships with the package. Or pin it with `texts = [{ url = "https://...", sha256 = "<hex>" }]`, adding `member` and `text_sha256` for a file inside an archive. `redistributable = false` and `copyright = [...]` are also accepted.
- `[[exception]]` needs `package`, `family`, `license`, `versions`, `reason` and `expires`. Expired and unmatched entries fail, as in `security.toml`.

Editor checks work as for `security.toml`, with `.dx/schema/license.schema.json`.

### The first run fails

With no `license.toml`, a new project usually fails like this:

```text
uv.lock: error: pytest@9.2.0 license UNKNOWN denied in distributed [license/UNKNOWN]
Cargo.lock: error: which@8.0.6 license MIT missing-notice-text in distributed [license/missing-notice-text]
```

If you don't ship the project, say so. Then only `blocked` licenses fail:

```toml
[distribution]
internal = ["//..."]
```

If you do ship it, look up each package's license and add an entry. Set `text_present` only when the text ships with the package.

```toml
[[inventory]]
package = "pytest"
family = "uv"
license = "MIT"
versions = "*"
text_present = true
```

## Accept a finding

```sh
dx security --accept GHSA-aaaa-bbbb-cccc:some-package --reason "Reviewed; no reachable code path." --expires 2027-03-01
dx license --accept some-package --reason "Reviewed by legal." --expires 2027-03-01
```

This appends an `[[exception]]` to `security.toml` or `license.toml`, pinned to the installed version, keeping your comments and order. Accepting the same thing again updates the reason and date. An `--accept` that matches nothing exits `2`. A missing file is created, along with its schema under `.dx/schema/`. Commit both.

## Advisory Data

`dx security` downloads current data into `.cache/dx/advisory`: OSV data per ecosystem (CPANSA for `cpan`), yanked versions, per-module OSV results and the trivy database when images are scanned. Unchanged data isn't downloaded again. It never falls back to old data: an unreachable source fails the run with `advisory_refresh_failed` (`audit_failed` for trivy).

- `--offline` uses what is on disk, and fails with `offline_required` if there is nothing.
- `DX_ADVISORY_BASE=<url>` reads from a mirror: `https://<host>/<path>` becomes `<url>/<host>/<path>`. `https://` and `file://` work. It doesn't apply to trivy, and `file://` can't answer for Bazel modules and `zig`.
