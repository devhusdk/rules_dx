# Lock and hub design

This page fixes how languages declare and fetch third-party packages. `lock-files.md` covers the lock files. Tool pins follow `manifest.md`.

## Terms

- A dependency set is a directory with a root manifest of one ecosystem. A manifest name can hold a folder: the set of `gradle/libs.versions.toml` is the folder that holds `gradle/`.
- A manifest listed by a workspace above it (`[workspace]` in `Cargo.toml`, `pnpm-workspace.yaml`, `[tool.uv.workspace]`, `workspace` in `pubspec.yaml`) roots no set. No other ecosystem has members.
- A lock is the one file a hub builds from.

## Registry

- Each ecosystem has one entry under `setup.hubs` in the `lang.json` of one language. Every language that uses it lists its name in `ecosystems`.
- `hub` is a repository name, or `*` for one repository per package.
- Code reads these values only through the generated registry.
- An ecosystem with no hub extension is not in `ecosystems`; a language with empty `ecosystems` has no set.

## Classes

An ecosystem is upstream class when all three hold, else dx class.

1. An upstream extension builds the hub from one lock file.
2. That file holds a digest for every archive.
3. Gazelle resolves imports from that file.

- Upstream class: `cargo`, `go`, `julia`, `maven`, `npm`, `pub` and `uv`. The `pnpm` hub has no lock.
- The others are dx class. Their lock is `<ecosystem>.lock.json`.
- `hex` reads `mix.exs` and `mix.lock`, for Elixir and Erlang. It locks a git package as the GitHub archive of its commit, and never runs `git`.

## Manifest

- Each language has one manifest, in the ecosystem's own format. A user edits only it to change a dependency.
- `MODULE.bazel` points to the lock and lists no package. C and C++ packages are the exception: they are Bazel modules.
- C# and F# use `Directory.Packages.props`. Java, Kotlin and Scala use `gradle/libs.versions.toml`.
- A second format of the same ecosystem is no manifest. `import.md` says how `dx init` turns it into one.
- dx reads a manifest and a lock with its own Rust parser, built on a TOML, JSON, XML or YAML crate, and starts no program for it. Broken input is an error with file and line, never a panic.
- `Gemfile`, `mix.exs`, `Package.swift`, `cpanfile` and `*.rockspec` are plain lists. Any other statement is an error that names the line and says what to write instead.
- The ecosystem's own resolver chooses versions. dx never solves.

## Sets

- A repository has one set per ecosystem, at its root. A second set exists only when two projects can't share a version.
- Code uses the nearest set at or above it.
- A program that links packages from two sets of one ecosystem fails, and the error names both sets.
- `dx add`, `dx update` and `dx remove` work the same way in every ecosystem.

## Extension

- A consumer loads a hub extension only from `@rules_dx//<lang>:extensions.bzl`, named for the ecosystem. When the language's toolchain extension has that name, `extension_name` in `lang.json` names the hub extension, such as `go_deps` and `julia_pkg`.
- A dx class extension has one tag, `lock`, with attributes `name` and `lock`, and `patches` for a fix to a locked package. A development hub sets `dev_dependency = True`.
- An upstream class extension is the upstream one under the rules_dx label. Its tag takes the lock label, and the manifest label if upstream needs it.
- No tag has a `sha256`, `integrity`, `digest`, `digests`, `checksums`, `version` or `url` attribute.
- No package is declared with `use_repo_rule` or one tag per package.
- `create_hubs` in `core/pins.bzl` creates the hubs of every dx class extension. `lock_extension` wraps it for a language that only needs one function returning a package's BUILD file.
- An archive downloads only with the lock's digest; a package without one fails the extension.
- Module extension facts hold only values derived from sha256-pinned inputs. An extension runs no resolver and returns `reproducible = True`.

## Hub

- The default hub name is the `hub` value. Another set is `<hub>_<dir>`, with `/` written as `.`.
- A set path with a character besides letters, digits, `_`, `-` and `/` fails generation.
- A `*` ecosystem has no hub name; `use_repo` lists the names its resolver prints with `--repos`.
- A dx class package is `@<hub>//<name>`, named as the ecosystem writes it; a NuGet name is lowercase. BUILD files never name a package repository.

## Stanza

- `dx init --apply` and `dx generate --apply` write the `use_extension`, tag and `use_repo` lines for a set at the workspace root whose lock exists and no stanza names. `uv`, `npm` and `pub` sets in other directories get them too.
- The stanza names only `@rules_dx` labels and adds no `bazel_dep`.
