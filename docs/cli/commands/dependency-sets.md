# Dependency sets

Look up how dx finds the dependencies of each language, and what `dx update`, `dx security` and `dx license` do with them.

A dependency set is one lock file plus the manifests it locks. A manifest is the file where you list your dependencies, such as `Cargo.toml`. A lock file records the exact version of each one, such as `Cargo.lock`.

You declare a set with a hub in `MODULE.bazel`, the file in the workspace root that lists the Bazel modules you use. A hub is one Bazel repository that holds a target for every locked package. This one makes a set named `crates`:

```starlark
crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(
    name = "crates",
    cargo_lock = "//:Cargo.lock",
    cargo_toml = "//:Cargo.toml",
)
use_repo(crate, "crates")
```

Then name the set in a command:

```sh
dx update crates
dx update --apply crates
dx security crates
dx license crates
```

[`dx generate --apply`](generate.md) adds many of these hubs for you. See [`dx update`](update.md) and [`dx security` and `dx license`](audit.md) for the flags and exit codes.

## Dependency Sets

dx reads sets from the hubs in the root `MODULE.bazel` and the files it `include()`s.

| Hub                                                                                                                                                                              | Set name                                                                       | Manifests                                                               | Locks                                                                                |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| `crate.from_cargo` of `@rules_rs//rs:extensions.bzl` or `cargo.from_cargo` of `@rules_dx//rust:extensions.bzl`, with `cargo_lock`                                                | `name`                                                                         | `cargo_toml` and its workspace members                                  | `cargo_lock`                                                                         |
| `maven.install` with `lock_file`                                                                                                                                                 | `name`, default `maven`                                                        | `MODULE.bazel`                                                          | `lock_file`                                                                          |
| `npm.npm_translate_lock` with `pnpm_lock`                                                                                                                                        | `name`                                                                         | `package.json` beside the lock                                          | `pnpm_lock`                                                                          |
| `uv.project`                                                                                                                                                                     | `<hub_name>-<pyproject directory name>`, or `<hub_name>` at the workspace root | `pyproject`                                                             | `lock`                                                                               |
| `go_deps.from_file` or `go.from_file` of `@rules_dx//go:extensions.bzl`, with `go_mod`                                                                                           | `go`, or the name you give `use_extension` when it has `isolate = True`        | `go_mod`                                                                | `go.sum` beside it                                                                   |
| `ruby.lock` of `@rules_dx//ruby:extensions.bzl`                                                                                                                                  | `name`                                                                         | `Gemfile` beside the lock                                               | `lock` and `Gemfile.lock` beside it                                                  |
| `composer.lock` of `@rules_dx//php:extensions.bzl`                                                                                                                               | `name`                                                                         | `composer.json` beside the lock                                         | `lock` and `composer.lock` beside it                                                 |
| `dub.lock` of `@rules_dx//d:extensions.bzl`                                                                                                                                      | `name`                                                                         | `dub.json` or `dub.sdl` beside the lock                                 | `lock` and `dub.selections.json` beside it                                           |
| `fpm.lock` of `@rules_dx//fortran:extensions.bzl`                                                                                                                                | `name`                                                                         | `fpm.toml` beside the lock                                              | `lock`                                                                               |
| `luarocks.lock` of `@rules_dx//lua:extensions.bzl`                                                                                                                               | `name`                                                                         | `*.rockspec` beside the lock                                            | `lock`                                                                               |
| `zig.lock` of `@rules_dx//zig:extensions.bzl`                                                                                                                                    | `name`                                                                         | `build.zig.zon` beside the lock                                         | `lock`                                                                               |
| `cpan.lock` of `@rules_dx//perl:extensions.bzl`                                                                                                                                  | `name`                                                                         | `cpanfile` beside the lock                                              | `lock` and `cpanfile.snapshot` beside it                                             |
| `hex.lock` of `@rules_dx//elixir:extensions.bzl`                                                                                                                                 | `name`                                                                         | `mix.exs` beside the lock, or `rebar.config` when there is no `mix.exs` | `lock` and `mix.lock` beside it, or rebar.lock for a rebar.config set                |
| `pub.from_lock` of `@rules_dx//dart:extensions.bzl`, `@rules_dart//dart/pub:extensions.bzl`, `@rules_flutter//flutter/pub:extensions.bzl` or `@rules_dx//flutter:extensions.bzl` | `name`                                                                         | `pubspec.yaml` beside the lock                                          | `pubspec.lock`                                                                       |
| `julia.from_manifest` of `@rules_dx//julia:extensions.bzl` or `pkg.from_manifest` of `@rules_julia//julia/pkg:extensions.bzl`                                                    | `name`                                                                         | `Project.toml` beside the lockfile                                      | `Manifest.toml` and `Manifest.bazel.json` beside the lockfile                        |
| `nuget.lock` of `@rules_dx//csharp:extensions.bzl`                                                                                                                               | `name`                                                                         | `paket.dependencies` beside the lock                                    | `lock` and `paket.lock` beside it                                                    |
| `opam.lock` of `@rules_dx//ocaml:extensions.bzl`                                                                                                                                 | `name`                                                                         | every .opam file beside the lock                                        | `lock` and every .opam.locked file beside it                                         |
| `swiftpm.lock` of `@rules_dx//swift:extensions.bzl`                                                                                                                              | `name`                                                                         | `Package.swift` beside the lock                                         | `lock` and `Package.resolved` beside it                                              |
| `cabal.lock` of `@rules_dx//haskell:extensions.bzl`                                                                                                                              | `name`                                                                         | `cabal.project` beside the lock                                         | `lock` and `cabal.project.freeze` beside it, and a stack.yaml.lock when there is one |
| `ansible.lock` of `@rules_dx//ansible:extensions.bzl`                                                                                                                            | `name`                                                                         | `requirements.yml` beside the lock                                      | `lock`                                                                               |
| `bicep.lock` of `@rules_dx//bicep:extensions.bzl`                                                                                                                                | `name`                                                                         | `*.bicep` beside the lock                                               | `lock`                                                                               |
| `powershell.lock` of `@rules_dx//powershell:extensions.bzl`                                                                                                                      | `name`                                                                         | `PSGallery.requirements.psd1` beside the lock                           | `lock`                                                                               |

- Hub arguments must be literal. A computed argument, two sets with one name, or two sets that own one manifest or lock exit `2` before anything runs.
- With no hubs, `dx update` exits `2`. With `--outdated` or `--pr` it still checks the [built-in names](update.md#selectors). For `dx security` and `dx license`, see [their scopes](audit.md#scopes).

## npm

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
- A check with `--offline` passes `--offline` to pnpm and `--repository_disable_download` to Bazel. `--apply` with `--offline` fails with `offline_required`.
- When a `.npmrc` sits beside the lock, set `npmrc = "//apps/web:.npmrc"` too, or rules_js fails with `Undeclared .npmrc file`. `dx generate --apply` sets it when it adds the hub. Every clone then needs that file, so commit it, without tokens. When git ignores the file, dx prints a note that names it.
- User and global `.npmrc` files are ignored. A `.npmrc` in the set directory applies.
- `dx security` reads the registry of a package from its `tarball` in the lock. A package without one comes from the registry that `.npmrc` or `pnpm-workspace.yaml` in the set directory sets for its scope, or else from npmjs.
- dx cannot see a registry that only your own `.npmrc` or your environment sets. If you wrote the lock with one, `dx security` treats its packages as npmjs packages and can report a private package as clean. Set the registry in the `.npmrc` or `pnpm-workspace.yaml` of the set directory instead.
- `pnpm_lock` must name a `pnpm-lock.yaml`. Any other file name is an `invalid_config` error, and dx exits `2`. `pnpm import` writes the lock from a `package-lock.json`, `npm-shrinkwrap.json` or `yarn.lock`. The `npm_package_lock` and `yarn_lock` attributes of `npm_translate_lock` run it for you on Linux and macOS; then set `pnpm_lock` instead.
- The set is unsupported when a parent `pnpm-workspace.yaml` makes it a member. A set with its own `pnpm-workspace.yaml` is its own root. A set under a parent whose `packages` is exactly `["."]` is accepted and runs with `--ignore-workspace`.
- `pnpm-lock.yaml` holds no licenses, so `dx license` reports `UNKNOWN` unless `license.toml` has `[[inventory]]` with `family = "npm"`.

## cargo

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
- `--apply` runs the pinned `cargo update --manifest-path <set directory>/Cargo.toml` and writes that `Cargo.lock`. With `set:package` it adds `-p <package>` for each package. Cargo picks versions that support the pinned Rust version when it can.
- A check runs `bazel fetch --repo=@<visible hub name>` and writes nothing. A `Cargo.lock` that no longer matches its manifests fails with `` `bazel fetch` exited <code> ``. A check with a package is unsupported.
- `DX_CARGO_BIN` and `DX_RUSTC_BIN` take absolute paths to override the pinned cargo and rustc.
- `--apply` with `--offline` fails with `offline_required`.
- Bazel evaluates every `crate.from_cargo` hub together, so one stale hub fails the check of every cargo set. Update the stale set first.
- dx reads `Cargo.lock` versions 1 to 4. A lock it cannot read is an error, in `dx generate` too, which does not repair it.
- `dx security` matches `Cargo.lock` crates against the `cargo` advisories. `dx license` reads each crate's own license. A path or git crate can need `[[inventory]]` with `family = "cargo"`.

## maven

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
- `dx generate --apply` creates what the lock needs: `third_party/BUILD.bazel` when it is missing, and the lock pinned with `bazel run @maven//:pin` when it is missing or empty. Gazelle finds the lock through `lock_file`. With a renamed `use_repo` it only prints what to add.
- `--apply` runs `bazel run @<repository>//:pin` with `RULES_JVM_EXTERNAL_REPIN=1`. A check runs `bazel fetch --repo=@<repository>`; a stale lock fails with `` `bazel fetch` exited <code> ``.
- A check is unsupported when `fail_if_repin_required` is `False` or computed, the lock is empty or lacks `__INPUT_ARTIFACTS_HASH` and `__RESOLVED_ARTIFACTS_HASH`, or the host sets `REPIN` or `RULES_JVM_EXTERNAL_REPIN`.
- Host `COURSIER_MIRRORS`, `COURSIER_REPOSITORIES`, `COURSIER_CREDENTIALS`, `COURSIER_CONFIG_DIR` and `SCALA_CLI_CONFIG` make the set unsupported.
- A set takes no `set:package` for update or check. Widen with `dx update <set>:<group>:<artifact> <version>`.
- `--outdated` compares the version in the lock, not the one in `MODULE.bazel`.
- A set whose manifest is a `libs.versions.toml` version catalog and whose lock has no `__INPUT_ARTIFACTS_HASH` runs the maven lock step instead. `--apply` resolves the versions the catalog names and rewrites `maven_install.json`. A check runs the lock step with `--check` and fails when the lock was not written for the current catalog. To move one artifact, edit its version in the catalog; `set:package` is refused. `--offline` fails with `offline_required`.
- `dx security` matches the lock's `artifacts` against the `maven` advisories. It reads the registry of an artifact from `repositories`. An artifact that `repositories` does not list is unassessed. `dx license` needs `[[inventory]]` with `family = "maven"`.

## nuget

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
- `--offline` fails with `offline_required`. A set takes no `set:package` for update.
- `dx security` matches `paket.lock` against the `nuget` advisories. `dx license` needs `[[inventory]]` with `family = "nuget"`.

## uv

```starlark
uv = use_extension("@rules_dx//python:extensions.bzl", "uv")
uv.declare_hub(hub_name = "pypi")
uv.project(
    hub_name = "pypi",
    lock = "//:uv.lock",
    pyproject = "//:pyproject.toml",
)
use_repo(uv, "pypi")
```

dx runs the uv version that rules_dx pins for `@dx_tools//:uv` and the pinned Python interpreter.

- `DX_UV_BIN` and `DX_UV_PYTHON` take absolute paths to override them. Otherwise dx resolves `@dx_tools//:uv` and `@rules_dx//python:interpreter_tool` through Bazel.
- A relative path is rejected, `PATH` is never searched, and a uv whose `uv --version` does not report the pinned version is rejected. With no usable tool, the set fails with `backend_unavailable` and the run exits `1`.

```sh
export "$(dx tool_resolve --label @dx_tools//:uv --var DX_UV_BIN --print)"
export "$(dx tool_resolve --label @rules_dx//python:interpreter_tool --var DX_UV_PYTHON --print)"
```

- `--apply` runs `uv lock` in the set directory and writes that lock only. A check runs `uv lock --check` and fails with `` `uv lock` exited 1 `` when stale.
- Both pass `--no-config --no-cache --no-python-downloads --python <DX_UV_PYTHON>` with an empty environment, so `HOME`, `XDG_CONFIG_HOME` and user `uv.toml` are ignored. `no-build-package` and `no-binary-package` under `[tool.uv]` are passed on as flags. A check with `--offline` adds `--offline`; a lock that needs a download fails with `` `uv lock` exited 1 ``, the same exit as a stale lock.
- The set is unsupported when your shell sets `UV_INDEX_URL`, `UV_EXTRA_INDEX_URL`, `UV_DEFAULT_INDEX`, `UV_INDEX`, `UV_FIND_LINKS`, `UV_NO_INDEX`, `UV_INDEX_STRATEGY`, `UV_CONFIG_FILE`, `UV_EXCLUDE_NEWER`, `UV_INSECURE_HOST` or `UV_NO_BUILD_ISOLATION`.
- A `uv.toml` in the set directory or a parent inside the workspace makes the set unsupported. So does a `pyproject.toml` with `[tool.uv.workspace]` in such a parent. A `[tool.uv]` key other than `sources`, `workspace`, `dev-dependencies`, `default-groups`, `conflicts`, `package`, `managed`, `override-dependencies`, `constraint-dependencies`, `no-build-package` or `no-binary-package` also makes the set unsupported.
- `set:package` without a version is unsupported: the set refreshes as a whole.
- dx reads `uv.lock` version 1, any revision. A package without a name or a known source is an error that names the file and the line.
- `dx security` matches every `uv.lock` package against the `pypi` advisories with PEP 440 versions and PEP 503 names. Workspace members and directories inside the workspace are skipped. Other packages from outside pypi.org are [unassessed](audit.md#packages-outside-a-registry). A `security.toml` exception uses `set = "<name>"` and a PEP 440 `versions` range.

## go

```starlark
go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//third_party/go:go.mod")
```

- The `go.mod` must parse and have no local-path `replace`. `go_env` or `go_env_inherit` in `go_deps.config` makes the set unsupported. So do these settings when `.bazelrc` sets them with `--repo_env` or `--action_env`: `GOPRIVATE`, `GONOPROXY`, `GONOSUMDB`, a `GOPROXY` that names a private proxy or only `direct` or `off`, and a `GOSUMDB` that is not Go's public database. An entry in `registry_mirrors` does not change this.
- dx copies `go.mod` and `go.sum` to a scratch directory and runs `bazel run @rules_dx//go/private/tools:go -- -C <scratch>/out mod download all` with `GOENV=off`, `GOWORK=off`, `GOTOOLCHAIN=local`, `GOFLAGS=-modcacherw` and an empty module cache. The Go SDK that rules_go registers must be 1.20 or newer, for `go -C`. It never edits `go.mod`; a changed `go.mod` fails the set.
- A check compares the generated `go.sum` with the committed one. `--apply` writes `go.sum` when the bytes differ. Entries are added, never pruned; prune with `go mod tidy`.
- It uses Go's public proxy and checksum database. Private modules are unsupported. A host `GOPROXY`, `GOPRIVATE`, `GONOPROXY`, `GONOSUMDB`, `GONOSUMCHECK`, `GOSUMDB`, `GOINSECURE`, `GOVCS` or `GOAUTH` makes the set unsupported.
- `--offline` fails with `offline_required` in both modes.
- A set takes no `set:package` without a version. Edit the `require` in `go.mod` and run `dx update --apply <set>`, or run `dx update <set>:<module> <version>`.
- `dx security` matches `go.mod` requirements against the `go` advisories. It reads `GOPRIVATE`, `GONOPROXY`, `GONOSUMDB`, `GOPROXY` and `GOSUMDB` from `go_deps.config` and from `--repo_env` and `--action_env` in `.bazelrc`. A module that one of the first three matches is unassessed. So is every module when `GOPROXY` names a private proxy or only `direct`, when `GOSUMDB` is not Go's own, or when one of them is inherited from your environment.
- dx cannot see Go settings that only your shell or `go env -w` sets. It then treats a private module as public and can report it as clean. Set `GOPRIVATE` in `go_deps.config` instead.

## ruby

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
- `--offline` fails with `offline_required`.
- `dx security` matches `Gemfile.lock` against the `rubygems` advisories. `dx license` needs `[[inventory]]` with `family = "ruby"`.

## julia

```starlark
julia = use_extension("@rules_dx//julia:extensions.bzl", "julia")
julia.from_manifest(
    name = "julia_app_pkgs",
    lockfile = "//julia/app:Manifest.bazel.json",
)
use_repo(julia, "julia_app_pkgs")
```

- `dx update <set>:<Package> <version>` sets the package's `[compat]` entry in `Project.toml`, keeping a leading `=` or `~`, and adds the entry when it is absent. A package not in `[deps]`, or an entry that lists several ranges, is refused. `--apply` then runs `Pkg.update` and the set's `julia_pkg_resolve`.
- `dx security` reads the versioned packages of `Manifest.toml` (format 2.0 or 2.1, stdlibs skipped) and matches them against the `Julia` advisories. Format 2.0 names no registry, so its packages are unassessed. Run `dx update --apply <set>` to write format 2.1.
- `dx update --apply <set>` needs a `julia_pkg_resolve` target in the package of the lock file, and a check needs a `julia_pkg_resolve_test` target there. Both rules come from `@rules_dx//julia:defs.bzl`. dx asks Bazel for the targets, so a macro can make them and they can have any name. Without the target the set is unsupported. When Bazel cannot load the package, the set fails and dx prints the error from Bazel. `<set>:<Package>` with `--apply` updates only that package.
- `--offline` fails with `offline_required`.
- `Manifest.toml` and `Manifest.bazel.json` must name the same versions, or a check fails and names the stale lock.

## composer

```starlark
composer = use_extension("@rules_dx//php:extensions.bzl", "composer")
composer.lock(
    name = "php_deps",
    lock = "//apps/php:composer.lock.json",
)
use_repo(composer, "php_deps")
```

- `composer.json` must sit beside `composer.lock.json`.
- A check runs `composer validate --check-lock --no-check-publish` with the pinned Composer. It takes no `set:package`.
- `dx update --apply <set>` runs the pinned Composer resolver, which rewrites both locks. `<set>:<vendor/name>` upgrades only that package.
- `dx update <set>:<vendor/name> <version>` edits the constraint in `composer.json` and runs the pinned Composer resolver, which rewrites `composer.lock.json` and `composer.lock`.
- `dx security` matches `composer.lock` against the `packagist` advisories. It reads the registry of a package from its `notification-url`. A package without one is unassessed. An older dx wrote the lock without it. To add it to every package, run `dx update --apply <set>:<vendor/name>` for one of them.

## cpan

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
- `dx update <set>:<Module> --apply` runs `carton update <Module>`, then the pinned cpan resolver, so the snapshot and `cpan.lock.json` change together. `--offline` fails with `offline_required`.
- `dx update <set>:<Module> <version> --apply` first rewrites the version on the module's `requires` line, keeping the operator, then refreshes as above.
- `cpanfile.snapshot` names no mirror. `dx security` treats every distribution in it as a public package.
- `dx security` matches the distributions of `cpanfile.snapshot` against the `cpan` advisories from the CPANSA release JSON.

## pub

```starlark
pub = use_extension("@rules_dx//dart:extensions.bzl", "pub")
pub.from_lock(
    name = "my_pub_deps",
    lock = "//third_party/dart:pubspec.lock",
)
use_repo(pub, "my_pub_deps")
```

- The pub lock step runs `dart pub` of the pinned Dart SDK and writes `pubspec.lock` with a `# dx inputs sha256:` line for `pubspec.yaml`.
- `dx update --apply <set>` runs the lock step with `dart pub upgrade` for every package. `dx update --apply <set>:<package>` upgrades only that package. `--offline` fails with `offline_required`.
- A check runs the lock step with `--check` and fails when `pubspec.lock` was not written for the current `pubspec.yaml`. A check takes no `set:package`. `--offline` fails with `offline_required`.
- A set whose `pubspec.yaml` has `sdk: flutter` runs `pub` of the pinned Flutter SDK instead: `--apply` runs `pub upgrade [<package>]`, and a check runs `pub get` that fails when `pubspec.lock` would change, offline when you pass `--offline`.
- `dx update <set>:<package> <version>` rewrites the package's constraint in `dependencies` or `dev_dependencies` of `pubspec.yaml`, keeping the `^`, exact or `>=` form, then upgrades the package as above. A package that is not declared there, or is declared as a map such as `sdk: flutter`, is refused.
- A package in `pubspec.lock` that is listed twice, has an unknown source, or lacks a version, source or dependency kind is an error that names the file and the line.
- `dx security` reads the hosted packages of `pubspec.lock` and matches them against the `Pub` advisories.

## luarocks

```starlark
luarocks = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
luarocks.lock(
    name = "rocks",
    lock = "//:luarocks.lock.json",
)
use_repo(luarocks, "rocks")
```

- `dx security` has no advisory source for luarocks, so it reports the set as not checked.
- `dx update --apply <set>` runs the pinned luarocks resolver, which resolves the `dependencies` of the `*.rockspec` from luarocks.org and rewrites `luarocks.lock.json`. `dx update` runs it in check mode. `<set>:<package>` is refused.

## dub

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
- `dx security` has no advisory source for dub, so it reports the set as not checked.

## fpm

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
- `dx security` has no advisory source for fpm, so it reports the set as not checked.

## zig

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
- `dx security` has no advisory source for zig, so it reports the set as not checked.

## opam

```starlark
opam = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
opam.lock(
    name = "opam",
    lock = "//:opam.lock.json",
)
use_repo(opam, "opam")
```

An opam set comes from a `<name>.opam` file with a `<name>.opam.locked` file beside it.

- `dx security`, `dx license` and `dx update` fail and name the `.opam.locked` file when it is missing.
- They also fail, and name the file and the line, when it is not valid opam syntax, has no `depends:` list, or has a package without a single `= "<version>"`. Run `opam lock`.
- `dx security`, `dx license` and `dx update` fail when it has merge conflict markers. Resolve the conflict, then run `dx update --apply <set>`.
- A check runs `opam install --locked --deps-only --dry-run --show-actions .` with the pinned opam. `--offline` fails with `offline_required`.
- `dx update --apply <set>` runs the pinned opam resolver, which rewrites `opam.lock.json` from the `*.opam.locked` files. It does not move versions.
- `dx update <set>:<package> <version>` edits the one literal version constraint of the package in `depends:` of the `.opam` file. It keeps the operator and the filters (`{>= "1.1.0" & with-test}`). It refuses a package that `depends:` does not list, one without a constraint, and one with two constraints. The version starts with a digit, or with `v` and a digit, and may hold `.`, `+`, `-`, `~` and `_`, such as `1.3.0`, `v0.17.0` or `0.9.0~rc1`.
- With a package, `--apply` then runs `opam upgrade <package>` and `opam lock` from the pinned opam and the opam-repository snapshot. It fails with `offline_required` under `--offline`.
- `dx security` matches the locked packages against the `opam` advisories.
- `dx security` and `dx license` leave out the OCaml compiler packages and dune, because the hub skips them and builds use the versions that rules_dx pins.

## swiftpm

```starlark
swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
swiftpm.lock(
    name = "swiftpkg",
    lock = "//:swiftpm.lock.json",
)
use_repo(swiftpm, "swiftpkg")
```

A swiftpm set comes from a `swiftpm.lock` tag in `MODULE.bazel` and is named after it. Its manifest is `Package.swift` beside the lock file. Its locks are `Package.resolved` and the lock file.

- `dx update <set>` resolves `Package.swift` with the managed Swift in a copy and compares the result with `Package.resolved`. It also checks that the lock file matches.
- `dx update --apply <set>` runs `swift package update`, then rewrites the lock file. `--offline` fails with `offline_required`.
- `dx update --apply <set>:<package> <version>` edits the `from:` or `exact:` version of the package, then runs `swift package update <package>`. The package is named by its identity (`swift-log`, the last segment of its URL without `.git`) or by its URL without the scheme and `.git` (`github.com/apple/swift-log`), which is the name `--outdated` prints. A package that is not declared, or is pinned by `branch:`, `revision:` or `path:`, is refused.
- `dx security` matches `Package.resolved` against the `swifturl` advisories. A package from a Swift package registry or from a private Git host is unassessed.
- Commands that read `Package.resolved` fail, and name the file and the line, when it is not valid. This covers a file version other than 2 or 3, a pin without an identity, a kind, a location or a state, and a package pinned twice. It also covers an unknown key and an empty value. Run `swift package resolve` with Swift 5.6 or newer.

## hex

```starlark
hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
hex.lock(
    name = "hex",
    lock = "//:hex.lock.json",
)
use_repo(hex, "hex")
```

- A hex set reads `mix.exs` and `mix.lock`, or `rebar.config` and `rebar.lock`, in the directory of the `hex.lock` `lock` label. `hex.lock.json` is built from them.
- `dx update <set>` checks `mix.lock` with `mix deps.get`, then checks that `hex.lock.json` matches it. `dx update --apply <set>` runs `mix deps.update --all`, then rebuilds `hex.lock.json` with the hex lock step. Both use the pinned mix. A rebar set runs `rebar3 lock` and `rebar3 upgrade --all` instead.
- `dx update <set>:<package> <version>` edits the requirement in the `deps` of `mix.exs`, keeping the operator, then runs `mix deps.update <package>`.
- `dx update --apply <set>:<package>` runs `mix deps.update <package>`, or `rebar3 upgrade <package>` for a rebar set, then rebuilds `hex.lock.json`. A check takes no `set:package`. `--offline` fails with `offline_required`.
- `dx security` matches the lock against the `hex` advisories. It reads the registry of a package from the URLs of its `archives`.

## cabal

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
- A check runs the cabal lock step with `--check`. `--apply` runs it and keeps both lock files in step. `--offline` fails with `offline_required`.
- A set takes no `set:package` without a version. `dx update <set>:<package> <version> --apply` rewrites the bound in `build-depends` first, then resolves again.
- `dx security` matches the `any.<name> ==<version>` pins of `cabal.project.freeze` against the `hackage` advisories. Flags and `installed` boot packages are skipped.
- A `stack.yaml.lock` next to `cabal.project` joins the set's locks. `dx security` also reads the `hackage:` entries it completes under `packages:`.

## ansible

```starlark
ansible = use_extension("@rules_dx//ansible:extensions.bzl", "ansible")
ansible.lock(
    name = "ansible_collections",
    lock = "//:ansible.lock.json",
)
use_repo(ansible, "ansible_collections")
```

- `ansible.lock.json` is `lock`; `requirements.yml` is the manifest and must sit beside it. Each `collections` entry needs a `namespace.collection` `name` and an exact `version`. dx does not resolve collection dependencies, so list them too.
- `dx update --apply <set>` runs the pinned Galaxy resolver, which downloads each Galaxy archive and rewrites `ansible.lock.json`. `dx update` runs it in check mode. It does not move versions, and `<set>:<namespace.collection>` is refused. `--offline` fails with `offline_required`.
- A locked collection is `@<set>//<namespace.collection>`, for example `@ansible_collections//ansible.posix`. It brings the collections it depends on. `@<set>//:collections` is every collection of the set. `dx generate` writes these labels in `deps`: see [Ansible imports](generate.md#ansible-imports).
- `dx security` has no advisory source for ansible, so it reports the set as not checked.

## bicep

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
- `dx security` has no advisory source for bicep, so it reports the set as not checked.

## powershell

```starlark
powershell = use_extension("@rules_dx//powershell:extensions.bzl", "powershell")
powershell.lock(
    name = "psgallery",
    lock = "//:powershell.lock.json",
)
use_repo(powershell, "psgallery")
```

- `PSGallery.requirements.psd1` must sit beside `powershell.lock.json` and name an exact version for each module.
- `dx update --apply <set>` runs the pinned PowerShell resolver, which reads the manifest and rewrites `powershell.lock.json`. `dx update` runs it in check mode. It does not move versions, `<set>:<package>` is refused, and `dx update --outdated` checks no registry.
- `dx security` has no advisory source for powershell, so it reports the set as not checked.
