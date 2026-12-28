# Lock and hub design

This page fixes how languages lock, fetch and resolve third-party packages. Tool pins follow `layout.md`.

## Terms

- A dependency set is a directory with a root manifest of one ecosystem. A manifest name can hold a folder: the set of `gradle/libs.versions.toml` is the folder that holds `gradle/`.
- A manifest listed by a workspace above it (`[workspace]` in `Cargo.toml`, `pnpm-workspace.yaml`, `[tool.uv.workspace]`, `workspace` in `pubspec.yaml`) roots no set. No other ecosystem has members.
- A lock is the one file a hub builds from.

## Registry

- Each ecosystem has one entry under `setup.hubs` in the `lang.json` of one language. Every language that uses it lists its name in `ecosystems`.
- `hub` is a repository name, or `*` for one repository per package.
- Code reads these values only through the generated registry.
- An ecosystem with no hub extension is not in `ecosystems`; a language with empty `ecosystems` has no set.

## Foreign formats

`dx security` and `dx license` read one version of each foreign format; any other fails and names the supported one.

- `pnpm-lock.yaml`: `lockfileVersion` 9.0.
- `.gitleaks.toml`: `[[allowlists]]`; `[allowlist]` is rejected.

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

## Lock

- A dependency set has one lock, next to its root manifest.
- A resolver writes its own state file; no hub or Gazelle code reads it.
- Only the lock step writes a lock or state file. The tree holds no `*.digests.json`.
- A state file the resolver deletes is deleted from the set when the lock records its bytes; any other copy stops the lock step before it writes.
- A dx class lock names every closure package with one exact version.

## dx lock schema

- `core/modules/lock.schema.json` is the schema of each `<ecosystem>.lock.json`.
- `inputs` maps the manifest, state and source files to their sha256, and each file of the hub's `toolchain_inputs` too. The cabal hub names `@rules_dx//haskell:ghc_version`, written from `haskell/pins.json`: the GHC version, and the target triple and boot packages of the GHC of each platform, because they fix what the solve takes. A GHC bump or a new platform therefore makes every cabal lock stale. The composer hub names `@rules_dx//php:php_version`, the pinned PHP version, because the solve only takes releases that run on it. The nuget hub names `@rules_dx//dotnet:target_framework`, the framework the solve uses when the manifest names none.
- A file a member holds in a subfolder is in `inputs` under its relative path. The lock tool checks it; the build check sees only the files beside the lock.
- A cabal lock is solved once per platform that has a GHC, in one run on any host. The lock tool gives cabal the target triple and the boot packages of the platform from `haskell/pins.json`, and each solve starts from the versions the earlier ones chose. A CPAN lock is read from `cpanfile.snapshot`, so it is the same on every host, but the snapshot holds the prerequisites `carton install` found on one platform: a distribution's `Makefile.PL` can choose them by running Perl code.
- A swiftpm lock is also stale when a package has no `swift_c_standard` or `swift_cxx_standard`. Both are `null` for a package that declares none. The hub refuses such a lock, and the lock step resolves the package again. A package that does not record in `swift_requests` which traits it asks of its dependencies makes the lock stale too. `swift_declared_traits` has the traits of the package itself. The lock step needs both to find the traits of a package without a download of the packages that did not change.
- An fpm lock is stale in the same way when a package has no `fpm_source_dir`, the `source-dir` of the `[library]` table in its `fpm.toml` or `src`. A branch, or a git dependency with no `tag` or `rev`, is locked to its commit and keeps it until `--upgrade`. The include directories, macros and preprocessing of the package are recorded only where they differ from the fpm defaults. `provides` names the modules that the sources in that directory declare.
- `provides` lists a package's import names. `dev` marks a development-only package. `extra` holds other ecosystem data.
- `packages` is sorted by `name` and keys are sorted: the same inputs and registry state give the same bytes.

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

## Lock step

- `resolver` labels one runnable rules_dx target. dx runs `bazel run <resolver> -- --dir <set directory>`, plus `--check` to compare only.
- A `dx_subcommand` resolver target runs `dx <lang>_lock` from the prebuilt dx, each `path_args` entry as `<flag>=<absolute path>`.
- A lock tool is the `resolver` label in `lang.json` and that package's crate `<lang>_lock`, its binary, and the `dx_subcommand` target `lock`. The `dx <lang>_lock` subcommand, its prebuilt label and the package's access to the lock crates follow from the label.
- No user BUILD file declares a lock, pin, resolve or digest target. Gazelle writes one `dx_lock_check` target per set, `<set>_lock_check`, in the nearest package at or above the lock.
- `dx_lock_check` is not public API. Only the targets Gazelle writes load it, from `@rules_dx//core:lock_check.bzl`; `core/defs.bzl` does not export it.
- `dx generate --apply` runs the step for a set with a missing or stale lock, `dx update` to move versions, and the `<set>_lock_check` validation action fails a build that reaches a stale lock.
- A dx class lock is stale when an `inputs` file has another sha256. For upstream class the resolver's frozen mode decides.
- The `pub`, `maven` and `julia` locks carry the manifest's sha256: a `# dx inputs sha256: <hex>` line after the header comments of `pubspec.lock` and `Manifest.toml`, a top-level `"__DX_INPUTS_SHA256"` key in `maven_install.json`. A matching marker is fresh without starting `dart`, `java` or `julia`; any other is stale.
- `dx check` and `dx generate` skip a `maven_install.json` with `__INPUT_ARTIFACTS_HASH`.
- The step runs the resolver rules_dx pins by sha256, starts no host program and keeps the resolver's home, cache and config in a scratch directory.
- The `maven` resolver runs the rules_jvm_external Maven resolver with the pinned JDK. A library that others ask for in different versions gets the highest one, as in Gradle and sbt. A set with a `pom.xml` and no Gradle or sbt build file gets the nearest one, as in Maven, and the highest only when no version is in all the ranges that name the library. A version from the catalog or its BOMs wins over both.
- The `pub` resolver runs `pub get` of the pinned Dart SDK on a copy of `pubspec.yaml` and `pubspec.lock`, with only the pinned coreutils `chmod` on `PATH`.
- The `julia` resolver runs `Pkg` of the pinned Julia on a copy of the set with an empty `PATH`, then writes `Manifest.bazel.json` from `Manifest.toml`.
- A step whose `inputs` match makes no network request, and a package with unchanged name, version and URLs keeps its entry.

## Imports

- Extension tags in `MODULE.bazel` name locks and hubs. An import resolves through the nearest lock at or above it and no other. Without one, it resolves through the extension's default hub, then the other hubs. Two hubs at one step fail, as does a default hub without a lock when another has the import.
- `# gazelle:dx_external` chooses a lock or turns an ecosystem off.
- `imports` is `provides` when the lock lists each package's import names. The longest matching entry wins. NuGet names match in any case. A package name wins over an assembly name, and an assembly name wins over a namespace the assembly declares. One Gazelle parser reads these locks; `gazelle/common/external.go` lists the exceptions.
- `imports` is `name` otherwise, and the language's Gazelle code maps an import to a package name.
- `uv.lock` has no import names. `dx generate --apply` reads them from the locked wheels, only for imports that failed, and writes `# gazelle:resolve` lines. Gazelle itself uses no network.
- `cabal` lists the modules each main library exposes, and only an exact match counts. A module that no locked package has resolves to the GHC boot package that owns it.
- `opam` lists the public modules of every library of the package.
- `terraform` lists provider addresses, such as `registry.terraform.io/hashicorp/null`, and only an exact match counts.
- A Gazelle language reads the lock by naming its ecosystem in `External`. A locked import then needs no `# gazelle:resolve` line, and an import no lock provides fails generation and names the manifest to edit.

## Checks

- Each ecosystem has one fixture set under `<lang>/tests/fixtures/`. One test runs its resolver with an empty `PATH` against a registry fixture in runfiles and compares the lock bytes.
- One table test in `cli/adopt` plans the stanza for every registry entry.
- One table test in `gazelle/common` resolves an import from each ecosystem's fixture to its hub label with no directive.
