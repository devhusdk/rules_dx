# Lock file design

This page fixes what a lock holds, how it is written and how imports resolve through it. `locks.md` defines the terms.

## Lock

- A dependency set has one lock, next to its root manifest.
- A resolver writes its own state file; no hub or Gazelle code reads it.
- Only the lock step writes a lock or state file. The tree holds no `*.digests.json`.
- A state file the resolver deletes is deleted from the set when the lock records its bytes; any other copy stops the lock step before it writes.
- A dx class lock names every closure package with one exact version.

## dx lock schema

- `core/modules/lock.schema.json` is the schema of each `<ecosystem>.lock.json`.
- `inputs` maps the manifest, state and source files to their sha256, and each file of the hub's `toolchain_inputs` too. The cabal hub names `@rules_dx//haskell:ghc_version`, written from `haskell/pins.json`: the GHC version, and the target triple and boot packages of the GHC of each platform, because they fix what the solve takes. A GHC bump or a new platform therefore makes every cabal lock stale. The composer hub names `@rules_dx//php:php_version`, the pinned PHP version, because the solve only takes releases that run on it. The nuget hub names `@rules_dx//dotnet:target_framework`, the framework the solve uses when the manifest names none.
- A file a member holds in a subfolder is in `inputs` under its relative path. The lock tool checks it.
- A cabal lock is solved once per platform that has a GHC, in one run on any host. The lock tool gives cabal the target triple and the boot packages of the platform from `haskell/pins.json`, and each solve starts from the versions the earlier ones chose. A CPAN lock is read from `cpanfile.snapshot`, so it is the same on every host, but the snapshot holds the prerequisites `carton install` found on one platform: a distribution's `Makefile.PL` can choose them by running Perl code.
- A swiftpm lock is also stale when a package has no `swift_c_standard` or `swift_cxx_standard`. Both are `null` when a package declares none. The hub refuses such a lock, and the lock step resolves the package again. A package that does not record in `swift_requests` which traits it asks of its dependencies makes the lock stale too. `swift_declared_traits` has the traits of the package itself. With both, unchanged packages need no download.
- An fpm lock is stale in the same way when a package has no `fpm_source_dir`, the `source-dir` of the `[library]` table in its `fpm.toml` or `src`. A branch, or a git dependency with no `tag` or `rev`, is locked to its commit and keeps it until `--upgrade`. The include directories, macros and preprocessing of the package are recorded only where they differ from the fpm defaults. `provides` names the modules that the sources in that directory declare.
- A Composer lock is stale in the same way when a package has no `composer_functions`, the functions that its `autoload.files` declare. `dx generate` matches them on the full name; `provides` also matches the names below it.
- A luarocks lock records what each rock asks of others in `lua_deps`, rock to version bounds, so a kept rock keeps its bounds without a download. A kept rock with `deps` and no `lua_deps` gets its rockspec read again. `lua_platform_deps` holds the needs of a rock on one platform, which are not locked; the lock step warns about each.
- `provides` lists a package's import names. `dev` marks a development-only package. `extra` holds other ecosystem data.
- `packages` is sorted by `name` and keys are sorted: the same inputs and registry state give the same bytes.

## Lock step

- `resolver` labels one runnable rules_dx target. dx runs `bazel run <resolver> -- --dir <set directory>`, plus `--check` to compare only.
- A `dx_subcommand` resolver target runs `dx <lang>_lock` from the prebuilt dx, each `path_args` entry as `<flag>=<absolute path>`.
- A lock tool is the `resolver` label in `lang.json` and that package's crate `<lang>_lock`, its binary, and the `dx_subcommand` target `lock`. The `dx <lang>_lock` subcommand, its prebuilt label and the package's access to the lock crates follow from the label.
- No user BUILD file declares a lock, pin, resolve or digest target. Gazelle writes one `dx_dependency_set` per set, named after it, in the nearest package at or above the lock. It declares `<set>.license`, `<set>.security` and `<set>.update`, each a manual run of the matching dx command.
- `dx generate --apply` runs the step for a set with a missing or stale lock, and `dx update` moves versions. `dx update` without `--apply` is what finds a stale lock; no build action does.
- A dx class lock is stale when an `inputs` file has another sha256. For upstream class the resolver's frozen mode decides.
- The `pub`, `maven` and `julia` locks carry the manifest's sha256: a `# dx inputs sha256: <hex>` line after the header comments of `pubspec.lock` and `Manifest.toml`, a top-level `"__DX_INPUTS_SHA256"` key in `maven_install.json`. A matching marker is fresh without starting `dart`, `java` or `julia`; any other is stale.
- `dx update` and `dx generate` skip a `maven_install.json` with `__INPUT_ARTIFACTS_HASH`.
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

## Foreign formats

`dx security` and `dx license` read one version of each foreign format; any other fails and names the supported one.

- `pnpm-lock.yaml`: `lockfileVersion` 9.0.
- `.gitleaks.toml`: `[[allowlists]]`; `[allowlist]` is rejected.

## Checks

- Each ecosystem has one fixture set under `<lang>/tests/fixtures/`. One test runs its resolver with an empty `PATH` against a registry fixture in runfiles and compares the lock bytes.
- One table test in `cli/adopt` plans the stanza for every registry entry.
- One table test in `gazelle/common` resolves an import from each ecosystem's fixture to its hub label with no directive.
