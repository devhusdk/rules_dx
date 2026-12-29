# `dx add`

Use `dx add` to start using a package. It writes it to your manifest, such as `Cargo.toml` or `package.json`, and refreshes the lock file.

```sh
dx add --apply crates:anyhow
dx add --apply crates:anyhow 1.0.100
dx add --apply --group=dev web:vitest
dx add --apply go:github.com/google/go-cmp
```

The part before `:` is the [dependency set](dependency-sets.md), the name `MODULE.bazel` gives to one lock file and its manifests. The set must already exist: for the first package of a language, write it into the manifest yourself and run [`dx generate --apply`](generate.md). After you import the package in your code, run `dx generate --apply` again to add it to your targets' `deps`. If no source imports a Maven library, such as a JDBC driver, add its alias to the `runtime` or `testRuntime` list under `[bundles]` in `gradle/libs.versions.toml` first. `dx generate --apply` then adds it to your binaries and tests.

To change a version, use [`dx update`](update.md). To drop a package, use [`dx remove`](remove.md).

## Usage

```text
dx add [--apply] [--group=<name>] [--offline] <set:package> [version]
```

Without `--apply`, dx only checks that it can add the package, prints what it would do and exits `1`. Without a version it takes the latest stable one; a `bazel` set needs a version.

In `cabal`, `cargo`, `composer`, `julia`, `opam`, `pub` and `uv` sets your version is the minimum, so the lock may hold a newer one. To allow only one version, pin it in the manifest (such as `anyhow = "=1.0.100"`) and run `dx update --apply <set>`.

## Flags

| Flag                                                                                   | What it does                                                                                          |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `--apply`                                                                              | Writes the manifest and refreshes the lock.                                                           |
| `--group=<name>`                                                                       | Adds to this [group](#choose-the-group).                                                              |
| `--offline`                                                                            | No network. Needs a version. With `--apply`, fails before writing if the lock tool needs the network. |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                                                                |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                                                               |

## Scopes

One `set:package`, then an optional version.

### Choose the manifest

With several manifests in a set, dx uses the nearest one at or above your directory, else the first. A `Cargo.toml` with `[workspace]` and no `[package]` holds no packages: run `dx add` in a member folder, or use `--group=workspace`.

### Choose the group

Without `--group`, your code needs the package at run time.

| Set        | Groups                                                                                 |
| ---------- | -------------------------------------------------------------------------------------- |
| `cabal`    | `dev` (the first test suite).                                                          |
| `cargo`    | `dev`, `build`, `workspace` (`[workspace.dependencies]`).                              |
| `composer` | `dev`.                                                                                 |
| `cpan`     | `dev`, or a phase such as `test` or `build`.                                           |
| `hex`      | Any environment, such as `dev` or `test`.                                              |
| `npm`      | `dev`, `peer`, `optional`.                                                             |
| `opam`     | `dev` (for tests).                                                                     |
| `pub`      | `dev`.                                                                                 |
| `ruby`     | Any group, such as `dev` or `test`.                                                    |
| `uv`       | A `[dependency-groups]` name, or `extra:<name>` for `[project.optional-dependencies]`. |

Other sets have no groups.

### What it can add

| Set        | Edit                                                                                            |
| ---------- | ----------------------------------------------------------------------------------------------- |
| `bazel`    | `bazel_dep` in `MODULE.bazel`.                                                                  |
| `cabal`    | `build-depends` in your `.cabal` file.                                                          |
| `cargo`    | `Cargo.toml`.                                                                                   |
| `composer` | `composer.json`.                                                                                |
| `cpan`     | A `requires` line in the `cpanfile`.                                                            |
| `go`       | A `require` line in `go.mod`.                                                                   |
| `hex`      | `deps` in `mix.exs`.                                                                            |
| `julia`    | `[deps]` and `[compat]` in `Project.toml`. Needs the network for the UUID.                      |
| `maven`    | `[libraries]` in `gradle/libs.versions.toml`. Write it as `<set>:<group>:<artifact> <version>`. |
| `npm`      | `package.json`.                                                                                 |
| `nuget`    | `PackageVersion` in `Directory.Packages.props`.                                                 |
| `opam`     | `depends` in your `.opam` file.                                                                 |
| `pub`      | `pubspec.yaml`.                                                                                 |
| `ruby`     | A `gem` line in the `Gemfile`.                                                                  |
| `swiftpm`  | `.package` in `Package.swift`. Write it as `<set>:github.com/<owner>/<repo>`.                   |
| `uv`       | `pyproject.toml`.                                                                               |

For other sets, edit the manifest and run `dx update --apply <set>`. dx keeps your comments and formatting, and refuses a package the manifest already declares.

### Private packages

To find the latest version, dx sends the package name to the language's public registry. If a public package shares your private one's name, you get the public one, so give a version.

dx skips the lookup and fails when it can see another registry: the lock has the package from one, or `.cargo/config.toml`, `.npmrc`, `pnpm-workspace.yaml`, the `Gemfile` `source` or `.bundle/config` names one. It also fails when a `uv.toml` exists or `[tool.uv]` sets an index. Settings outside the workspace aren't read.

### Refresh the lock

After editing, dx runs the set's lock tool. If that fails, dx keeps your manifest edit, restores the lock and prints what to run next. A `bazel` set has no lock tool, so review the diff and build; if your other dependencies need a newer version of the module, dx restores your files and names it (`--offline` skips this check).

## Output

```text
dx: added crates:anyhow at 1.0.100 to Cargo.toml and refreshed crates via `cargo update --workspace` automatically (resolver-owned)
```

Without `--apply`:

```text
dx: package_edit_failed: add pending: crates:anyhow 1.0.100 is not declared in Cargo.toml
next: run `dx add crates:anyhow 1.0.100 --apply`.
```

JSON has an `add_declared` notice or an `error` (`package_edit_failed`, `offline_required`, or `update_failed` if the lock tool failed). There are no reports.

## Exit codes

| Code | Meaning                                                                                                                                       |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Added, and the lock refreshed.                                                                                                                |
| `1`  | Without `--apply`, the package isn't there yet. It's already declared, the set can't add packages, or a lookup, edit or the lock tool failed. |
| `2`  | Usage error, including an unknown set.                                                                                                        |
| `36` | dx found the lock tool but could not start it.                                                                                                |
