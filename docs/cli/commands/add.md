# `dx add`

Use `dx add` to start using a package. It writes the package to the file where your project lists its dependencies, such as `Cargo.toml` or `package.json`, and refreshes the lock file.

```sh
dx add --apply crates:anyhow
dx add --apply crates:anyhow 1.0.100
dx add --apply --group=dev web:vitest
dx add --apply go:github.com/google/go-cmp
```

The part before the first `:` is the [dependency set](dependency-sets.md): the name `MODULE.bazel` gives to one lock file and its manifests. The rest is the package. The command is the same in every language.

The set must exist before you can add to it. For the first package of a language, write the package in the manifest yourself and run [`dx generate --apply`](generate.md), which makes the lock file and the set for most languages.

After you import the new package in your code, run `dx generate --apply` to add it to the `deps` of your targets.

To move a package to another version, use [`dx update`](update.md). To stop using one, use [`dx remove`](remove.md).

## Usage

```text
dx add [--apply] [--group=<name>] [--offline] <set:package> [version]
```

Without `--apply`, dx changes nothing. It checks that it can add the package, prints what it would add and exits `1`.

Without a version, dx takes the latest stable one. A `bazel` set needs a version.

In a `cabal`, `cargo`, `composer`, `julia`, `opam`, `pub` or `uv` set, the version you give is the lowest one you accept. The lock can hold a newer one. To allow only one version, write that in the manifest, such as `anyhow = "=1.0.100"` in `Cargo.toml`, and run `dx update --apply <set>`.

dx keeps your comments and formatting. It refuses a package that the manifest already declares.

### Choose the manifest

When the set has more than one manifest, dx uses the nearest one at or above the directory you run it in. When none is above you, it uses the first manifest of the set.

A `Cargo.toml` with `[workspace]` and no `[package]` holds no packages of its own. Run `dx add` in a member folder, or use `--group=workspace`.

### Choose the group

A group says what you need the package for. Without `--group`, your code needs it at run time.

| Set        | Groups                                                                                                      |
| ---------- | ----------------------------------------------------------------------------------------------------------- |
| `cabal`    | `dev`, for the first test suite in the file.                                                                |
| `cargo`    | `dev`, `build` and `workspace`, for the `[workspace.dependencies]` table.                                   |
| `composer` | `dev`.                                                                                                      |
| `cpan`     | `dev`, or a phase such as `test` or `build`.                                                                |
| `hex`      | Any environment name, such as `dev` or `test`.                                                              |
| `npm`      | `dev`, `peer` and `optional`.                                                                               |
| `opam`     | `dev`, for packages your tests need.                                                                        |
| `pub`      | `dev`.                                                                                                      |
| `ruby`     | Any group name, such as `dev` or `test`.                                                                    |
| `uv`       | Any name, for that entry in `[dependency-groups]`. `extra:<name>` is for `[project.optional-dependencies]`. |

Other sets have no groups.

### What it can add

| Set        | Edit                                                                                                                |
| ---------- | ------------------------------------------------------------------------------------------------------------------- |
| `bazel`    | A `bazel_dep` in `MODULE.bazel`.                                                                                    |
| `cabal`    | An entry in the `build-depends` of your `.cabal` file.                                                              |
| `cargo`    | An entry in `Cargo.toml`.                                                                                           |
| `composer` | An entry in `composer.json`.                                                                                        |
| `cpan`     | A `requires` line in the `cpanfile`.                                                                                |
| `go`       | A `require` line in `go.mod`.                                                                                       |
| `hex`      | An entry in the `deps` of `mix.exs`.                                                                                |
| `julia`    | An entry in the `[deps]` and `[compat]` of `Project.toml`. dx needs the network to look up the UUID of the package. |
| `maven`    | An entry under `[libraries]` in `gradle/libs.versions.toml`. Write it as `<set>:<group>:<artifact> <version>`.      |
| `npm`      | An entry in `package.json`.                                                                                         |
| `nuget`    | A `PackageVersion` in `Directory.Packages.props`.                                                                   |
| `opam`     | An entry in the `depends` of your `.opam` file.                                                                     |
| `pub`      | An entry in `pubspec.yaml`.                                                                                         |
| `ruby`     | A `gem` line in the `Gemfile`.                                                                                      |
| `swiftpm`  | A `.package` in `Package.swift`. Write it as `<set>:github.com/<owner>/<repo>`.                                     |
| `uv`       | A requirement in `pyproject.toml`.                                                                                  |

For any other set, write the package in the manifest and run `dx update --apply <set>`.

### Private packages

To find the latest version, dx sends the name of the package to the public registry of the language. If a public package has the same name as your private one, dx adds the public one. Give a version to skip that lookup.

dx does not look up a name, and fails for it, when:

- The lock file has the package from another registry.
- `cargo`: `.cargo/config.toml` in the set directory or a folder above it sets another default registry or replaces crates.io.
- `npm`: `.npmrc` or `pnpm-workspace.yaml` in the set directory sets another registry for its scope or for all packages.
- `ruby`: a `source` line of the `Gemfile` outside a block names another registry or an address that dx cannot read, or `.bundle/config` sets a mirror for rubygems.org.
- `uv`: `uv.toml` exists, or `[tool.uv]` names an index.

dx does not read your own settings outside the workspace.

### Refresh the lock

After the edit, dx runs the lock tool of the set. Packages that are already locked keep their versions in a `cargo` set. In a `go` set, dx also adds the `// indirect` lines the new module needs. When that fails, dx keeps the edit, puts the lock back, and prints the command to run next. A `bazel` set has no lock tool to run, so review the diff and build. dx asks Bazel which version it uses. If your other dependencies need a newer one, dx puts your files back and names that version. With `--offline`, dx skips this check.

## Flags

| Flag                             | What it does                                                                                                     |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `--apply`                        | Write the manifest and refresh the lock.                                                                         |
| `--group=<name>`                 | Add the package to this [group](#choose-the-group).                                                              |
| `--offline`                      | Use no network. Needs a version. With `--apply`, it fails before it writes when the lock tool needs the network. |
| `--workspace <dir>`              | Use this workspace directory.                                                                                    |
| `-o, --output text\|json`        | Choose the output format.                                                                                        |
| `-q, --quiet`                    | Hide summaries.                                                                                                  |
| `-v, --verbose`                  | Show more logs.                                                                                                  |
| `--color auto\|always\|never`    | Set color output.                                                                                                |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                       |

## Scopes

One `set:package`, then an optional version. A set without a package, an unknown set and a second package are usage errors.

## Output

Text prints one line:

```text
dx: added crates:anyhow at 1.0.100 to Cargo.toml and refreshed crates via `cargo update --workspace` automatically (resolver-owned)
```

Without `--apply`, it prints the command that adds the package:

```text
dx: package_edit_failed: add pending: crates:anyhow 1.0.100 is not declared in Cargo.toml
next: run `dx add crates:anyhow 1.0.100 --apply`.
```

JSON emits `command_started`, an `add_declared` notice or an `error`, then `command_finished`. The error code is `package_edit_failed`, `offline_required`, or `update_failed` when the lock tool failed.

`dx add` writes no reports.

## Exit codes

| Code | Meaning                                                                                                                                                    |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | dx added the package and refreshed the lock.                                                                                                               |
| `1`  | Without `--apply`, the package is not there yet. The manifest already declares it. The set cannot add packages. A lookup, an edit or the lock tool failed. |
| `2`  | Usage error, including an unknown set.                                                                                                                     |
| `36` | dx found the lock tool but could not start it.                                                                                                             |
