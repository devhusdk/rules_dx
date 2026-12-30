# Dependency sets

Look up how dx finds the dependencies of each language, and what `dx update`, `dx security` and `dx license` do with them.

A dependency set is one lock file plus the manifests it locks. You declare one with a hub in `MODULE.bazel`, a repository that holds a target for every locked package:

```starlark
cargo = use_extension("@rules_dx//rust:extensions.bzl", "cargo")
cargo.from_cargo(
    name = "crates",
    cargo_lock = "//:Cargo.lock",
    cargo_toml = "//:Cargo.toml",
)
use_repo(cargo, "crates")
```

Then name it in a command:

```sh
dx update crates
dx update --apply crates
dx security crates
dx license crates
```

[`dx generate --apply`](generate.md) adds many of these hubs for you. Flags and exit codes are in [`dx update`](update.md) and [`dx security` and `dx license`](audit.md).

If a registry needs a login, set up
[private dependencies](../../private-dependencies.md) first.

Unless a section says otherwise:

- `dx update <set>` checks that the lock is current, and `dx update --apply <set>` moves every package to the newest version your manifest allows.
- A check of `<set>:<package>` is refused.
- `--apply --offline` fails with `offline_required`, and so do most [checks](update.md#check-and-apply).
- `dx license` needs an [`[[inventory]]`](audit.md#licensetoml) entry with the set's family, except for cargo crates.

## Dependency Sets

dx reads sets from the hubs in the root `MODULE.bazel` and the files it `include()`s.

| Hub                                                                                                            | Set name                                                                       | Manifests                                     | Locks                                                         |
| -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------- | ------------------------------------------------------------- |
| `cargo.from_cargo` of `@rules_dx//rust:extensions.bzl`, with `cargo_lock`                                      | `name`                                                                         | `cargo_toml` and its workspace members        | `cargo_lock`                                                  |
| `maven.install` of `@rules_dx//java:extensions.bzl` with `lock_file`, and `maven.from_toml` with the same name | `name`, default `maven`                                                        | `libs_versions_toml`                          | `lock_file`                                                   |
| `npm.npm_translate_lock` of `@rules_dx//javascript:extensions.bzl` with `pnpm_lock`                            | `name`                                                                         | `package.json` beside the lock and in members | `pnpm_lock`                                                   |
| `deno.lock` of `@rules_dx//javascript:extensions.bzl`                                                          | `name`                                                                         | `deno.json` or `deno.jsonc` beside the lock   | `lock`                                                        |
| `uv.project` of `@rules_dx//python:extensions.bzl`                                                             | `<hub_name>-<pyproject directory name>`, or `<hub_name>` at the workspace root | `pyproject`                                   | `lock`                                                        |
| `go_deps.from_file` of `@rules_dx//go:extensions.bzl`, with `go_mod`                                           | `go`, or the name you give `use_extension` when it has `isolate = True`        | `go_mod`                                      | `go.sum` beside it                                            |
| `ruby.lock` of `@rules_dx//ruby:extensions.bzl`                                                                | `name`                                                                         | `Gemfile` beside the lock                     | `lock` and `Gemfile.lock` beside it                           |
| `composer.lock` of `@rules_dx//php:extensions.bzl`                                                             | `name`                                                                         | `composer.json` beside the lock               | `lock` and `composer.lock` beside it                          |
| `dub.lock` of `@rules_dx//d:extensions.bzl`                                                                    | `name`                                                                         | `dub.json` or `dub.sdl` beside the lock       | `lock` and `dub.selections.json` beside it                    |
| `fpm.lock` of `@rules_dx//fortran:extensions.bzl`                                                              | `name`                                                                         | `fpm.toml` beside the lock                    | `lock`                                                        |
| `luarocks.lock` of `@rules_dx//lua:extensions.bzl`                                                             | `name`                                                                         | `*.rockspec` beside the lock                  | `lock`                                                        |
| `zig.lock` of `@rules_dx//zig:extensions.bzl`                                                                  | `name`                                                                         | `build.zig.zon` beside the lock               | `lock`                                                        |
| `cpan.lock` of `@rules_dx//perl:extensions.bzl`                                                                | `name`                                                                         | `cpanfile` beside the lock                    | `lock` and `cpanfile.snapshot` beside it                      |
| `hex.lock` of `@rules_dx//elixir:extensions.bzl`                                                               | `name`                                                                         | `mix.exs` beside the lock                     | `lock` and `mix.lock` beside it                               |
| `pub.from_lock` of `@rules_dx//dart:extensions.bzl` or `@rules_dx//flutter:extensions.bzl`                     | `name`                                                                         | `pubspec.yaml` beside the lock                | `pubspec.lock`                                                |
| `julia_pkg.from_manifest` of `@rules_dx//julia:extensions.bzl`                                                 | `name`                                                                         | `Project.toml` beside the lockfile            | `Manifest.toml` and `Manifest.bazel.json` beside the lockfile |
| `nuget.lock` of `@rules_dx//csharp:extensions.bzl`                                                             | `name`                                                                         | `Directory.Packages.props` beside the lock    | `lock`                                                        |
| `opam.lock` of `@rules_dx//ocaml:extensions.bzl`                                                               | `name`                                                                         | every .opam file beside the lock              | `lock` and every .opam.locked file beside it                  |
| `swiftpm.lock` of `@rules_dx//swift:extensions.bzl`                                                            | `name`                                                                         | `Package.swift` beside the lock               | `lock` and `Package.resolved` beside it                       |
| `cabal.lock` of `@rules_dx//haskell:extensions.bzl`                                                            | `name`                                                                         | `cabal.project` beside the lock               | `lock` and `cabal.project.freeze` beside it                   |
| `ansible.lock` of `@rules_dx//ansible:extensions.bzl`                                                          | `name`                                                                         | `requirements.yml` beside the lock            | `lock`                                                        |
| `bicep.lock` of `@rules_dx//bicep:extensions.bzl`                                                              | `name`                                                                         | `*.bicep` beside the lock                     | `lock`                                                        |
| `terraform.lock` of `@rules_dx//terraform:extensions.bzl`                                                      | `name`                                                                         | `*.tf` and `*.tf.json` beside the lock        | `lock`                                                        |
| `apt.ubuntu` of `@bazel_linux_packages//apt:extensions.bzl`, with `lockfile`                                   | `name`                                                                         | `MODULE.bazel`                                | `lockfile`                                                    |
| `powershell.lock` of `@rules_dx//powershell:extensions.bzl`                                                    | `name`                                                                         | `PSGallery.requirements.psd1` beside the lock | `lock`                                                        |

Hub arguments must be literal. A computed argument, two sets with one name, or two sets that own one manifest or lock exit `2`. With no hubs, `dx update` exits `2` (`--outdated` and `--pr` still check the [built-in names](update.md#selectors)).

## Keep one set per program

A binary or test may use only one set of each language, because two sets can hold two versions of one package. `dx check //...` fails such a program with `mixed_dependency_sets`:

```text
//app:server uses packages from more than one cargo dependency set: crates in //app:server, tools_crates in //tools/log:log
```

Add the package to the set the program already uses, and point the target at it.

## npm

```starlark
npm = use_extension("@rules_dx//javascript:extensions.bzl", "npm")
npm.npm_translate_lock(
    name = "web",
    pnpm_lock = "//apps/web:pnpm-lock.yaml",
)
use_repo(npm, "web")

pnpm = use_extension("@rules_dx//javascript:extensions.bzl", "pnpm")
use_repo(pnpm, "pnpm")
```

- Load pnpm in the root `MODULE.bazel` as shown. Hubs without `pnpm_lock` are skipped.
- Members are the folders listed in `packages:` of the `pnpm-workspace.yaml` beside the lock. To add a package to one, run [`dx add`](add.md#choose-the-manifest) in its folder. A set under a parent workspace is unsupported, unless the parent's `packages` is exactly `["."]`.
- `--apply` rewrites only `pnpm-lock.yaml`; `<set>:<package>` updates just that package. With `--offline` a check works and `--apply` doesn't.
- A `.npmrc` beside the lock needs `npmrc = "//apps/web:.npmrc"` (`dx generate --apply` sets it). Commit it, without tokens. User and global `.npmrc` files are ignored.
- `dx security` can't see a registry set only in your own `.npmrc` or environment, so put it in the project's `.npmrc` or `pnpm-workspace.yaml`, or a private package can look clean.
- `pnpm_lock` must be a `pnpm-lock.yaml`. [`dx init --apply`](init.md#npm-yarn-and-bun-locks) converts npm, yarn and bun locks, or run `pnpm import`.

## deno

```starlark
deno = use_extension("@rules_dx//javascript:extensions.bzl", "deno")
deno.lock(
    name = "deno_deps",
    lock = "//:deno.lock",
)
use_repo(deno, "deno_deps")
```

- dx doesn't write a `deno.lock`, so `dx update` leaves it alone. To move a version, change it in `deno.json` and run `deno install`.
- `dx security` and `dx license` read `deno.lock` versions 4 and 5. They check its `npm` packages and name its `jsr` packages as not checked.

## cargo

```starlark
cargo = use_extension("@rules_dx//rust:extensions.bzl", "cargo")
cargo.from_cargo(
    name = "crates",
    cargo_lock = "//apps/rs:Cargo.lock",
    cargo_toml = "//apps/rs:Cargo.toml",
)
use_repo(cargo, "crates")
```

- `Cargo.toml` sits beside `Cargo.lock` and includes its `[workspace]` members. Import the hub with `use_repo`.
- `--apply` runs the pinned `cargo update`; `<set>:<package>` updates just that crate. `DX_CARGO_BIN` and `DX_RUSTC_BIN` override the tools (absolute paths).
- All cargo hubs are evaluated together, so one stale hub fails every check. Update it first.
- `dx license` reads each crate's own license. A path or git crate may need `[[inventory]]`.

## maven

List packages in a version catalog, `gradle/libs.versions.toml`:

```toml
[versions]
junit = "5.13.4"

[libraries]
guava = "com.google.guava:guava:33.4.0-jre"
junit-jupiter = { module = "org.junit.jupiter:junit-jupiter", version.ref = "junit" }
```

To take versions from a BOM (a package that lists versions for others), add it with `is_bom = "true"` and leave out the versions it lists:

```toml
[libraries]
spring-boot-bom = { module = "org.springframework.boot:spring-boot-dependencies", version = "3.5.0", is_bom = "true" }
spring-web = { module = "org.springframework.boot:spring-boot-starter-web" }
```

`dx generate --apply` writes `maven_install.json` and adds the hub:

```starlark
maven = use_extension("@rules_dx//java:extensions.bzl", "maven")
maven.from_toml(
    name = "maven",
    libs_versions_toml = "//:gradle/libs.versions.toml",
)
maven.install(
    name = "maven",
    lock_file = "//:maven_install.json",
)
use_repo(maven, "maven")
```

- `from_toml` and `install` need the same name. Name modules that also add to `@maven`, such as protobuf, in `known_contributing_modules`.
- On a version conflict the highest wins, as in Gradle and sbt. With a `pom.xml` and no Gradle or sbt file, the nearest wins, as in Maven. Your catalog or BOM always wins.
- Move one package with `dx update --apply <set>:<group>:<artifact> <version>`; without a version it is refused.
- `--outdated` compares the version in the lock, not the catalog.
- A lock that rules_jvm_external wrote stays with that tool. Don't set `COURSIER_*` or `REPIN` variables, or the set is unsupported.
- An artifact from a repository that `repositories` doesn't list is unassessed.

## nuget

```starlark
nuget = use_extension("@rules_dx//csharp:extensions.bzl", "nuget")
nuget.lock(
    name = "nuget",
    lock = "//third_party/dotnet:nuget.lock.json",
)
use_repo(nuget, "nuget")
```

The manifest is `Directory.Packages.props` beside the lock:

```xml
<Project>
  <PropertyGroup>
    <ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally>
  </PropertyGroup>
  <ItemGroup>
    <PackageVersion Include="Google.Protobuf" Version="3.37.1" />
    <PackageVersion Include="Newtonsoft.Json" Version="[13.0.3]" />
  </ItemGroup>
</Project>
```

- `3.37.1` is the lowest version you accept, and NuGet picks a higher one only when another package needs it. `[13.0.3]` allows only that one. Floating versions such as `2.*` fail.
- Without a `TargetFramework` in the manifest, rules_dx's pinned framework is used.
- For other versions in one project, add a second `Directory.Packages.props` there and a second `nuget.lock` named after the folder (`nuget_legacy` for `legacy/`). Code uses the nearest set above it.
- Move one package with `dx update --apply <set>:<package> <version>`.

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

- `--apply` runs `uv lock --upgrade`; `<set>:<package>` upgrades just that package.
- dx runs the pinned uv and Python with an empty environment, so user config is ignored. It never looks at `PATH`. Override with absolute paths:

```sh
export "$(dx tool_resolve --label @rules_dx//core/quality/artifacts:uv --var DX_UV_BIN --print)"
export "$(dx tool_resolve --label @rules_dx//python:interpreter_tool --var DX_UV_PYTHON --print)"
```

- `UV_*` index or config variables in your shell, a `uv.toml` in the set's folder or a parent, a parent `[tool.uv.workspace]`, or unfamiliar `[tool.uv]` keys make the set unsupported.
- Packages from outside pypi.org are [unassessed](audit.md#packages-outside-a-registry). Exceptions use `set = "<name>"` and a PEP 440 range.

## go

```starlark
go_deps = use_extension("@rules_dx//go:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//third_party/go:go.mod")
```

- `go.mod` needs Go 1.20 or newer and no local `replace`.
- A check compares `go.sum` with a fresh one. `--apply` never edits `go.mod`, so no version moves. `--apply` adds entries but never prunes them; use `go mod tidy`.
- Move a module by editing `go.mod` and running `dx update --apply <set>`, or with `dx update <set>:<module> <version>`.
- Only the public proxy and checksum database work. Private modules and `GOPRIVATE`, `GOPROXY` and similar settings make the set unsupported.
- `dx security` reads `GOPRIVATE` and friends from `go_deps.config` and `.bazelrc`, and marks matching modules unassessed. It can't see your shell or `go env -w`, so set `GOPRIVATE` in `go_deps.config`.

## ruby

```starlark
ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
ruby.lock(
    name = "gems",
    lock = "//apps/rb:ruby.lock.json",
)
use_repo(ruby, "gems")
```

`<set>:<gem>` upgrades just that gem.

## julia

```starlark
julia_pkg = use_extension("@rules_dx//julia:extensions.bzl", "julia_pkg")
julia_pkg.from_manifest(
    name = "julia_app_pkgs",
    lockfile = "//julia/app:Manifest.bazel.json",
)
use_repo(julia_pkg, "julia_app_pkgs")
```

- `--apply` rewrites `Manifest.toml` and `Manifest.bazel.json`; `<set>:<Package>` upgrades just that package.
- `dx update <set>:<Package> <version>` sets its `[compat]` entry, keeping `=` or `~`. Packages not in `[deps]` and multi-range entries are refused.
- For `dx security`, use manifest format 2.1: format 2.0 packages are unassessed.

## composer

```starlark
composer = use_extension("@rules_dx//php:extensions.bzl", "composer")
composer.lock(
    name = "php_deps",
    lock = "//apps/php:composer.lock.json",
)
use_repo(composer, "php_deps")
```

- `composer.json` sits beside the lock.
- `<set>:<vendor/name>` upgrades just that package; `dx update <set>:<vendor/name> <version>` edits `composer.json`.
- A lock written by an older dx has no registry URLs, so packages are unassessed. Run `dx update --apply <set>:<vendor/name>` once.

## cpan

```starlark
cpan = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
cpan.lock(
    name = "perl_app_cpan",
    lock = "//perl/app/third_party:cpan.lock.json",
)
use_repo(cpan, "perl_app_cpan")
```

- `cpanfile` and `cpanfile.snapshot` sit beside the lock.
- `--apply <set>` only rewrites `cpan.lock.json` from the snapshot; it does not move versions.
- `cpanfile.snapshot` names no mirror, so `dx security` treats every distribution as public, private ones too.
- `dx update <set>:<Module> --apply` runs `carton update` for that module. Add a version to change the `requires` line first.

## pub

```starlark
pub = use_extension("@rules_dx//dart:extensions.bzl", "pub")
pub.from_lock(
    name = "my_pub_deps",
    lock = "//third_party/dart:pubspec.lock",
)
use_repo(pub, "my_pub_deps")
```

- For Flutter (`sdk: flutter` in `pubspec.yaml`), load `pub` from `@rules_dx//flutter:extensions.bzl`. `dx generate --apply` does that and writes the first lock.
- `--apply <set>:<package>` upgrades just that package; `<set>:<package> <version>` edits the constraint, keeping its form. Map entries such as `sdk: flutter` are refused.

## luarocks

```starlark
luarocks = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
luarocks.lock(
    name = "rocks",
    lock = "//:luarocks.lock.json",
)
use_repo(luarocks, "rocks")
```

The manifest is the `*.rockspec` beside the lock. There is no `<set>:<package>`, and no advisory source.

## dub

```starlark
dub = use_extension("@rules_dx//d:extensions.bzl", "dub")
dub.lock(
    name = "dub_deps",
    lock = "//d:dub.lock.json",
)
use_repo(dub, "dub_deps")
```

`dub.json` sits beside the lock. `--apply <set>:<package>` moves just that package. There is no advisory source.

## fpm

```starlark
fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
fpm.lock(
    name = "fpm_deps",
    lock = "//f:fpm.lock.json",
)
use_repo(fpm, "fpm_deps")
```

`fpm.toml` sits beside the lock. `--apply <set>:<package>` upgrades just that package. `--outdated` checks git dependencies pinned to a version tag. There is no advisory source.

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

- Each `.url` dependency needs an `https://` archive URL and a `.hash`; a wrong one fails and prints the right one. `.path` dependencies are skipped.
- The resolver does not move versions, so there is no `<set>:<package>`.
- `dx security` checks zig packages like [Bazel modules](audit.md#bazel-modules).

## opam

```starlark
opam = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
opam.lock(
    name = "opam",
    lock = "//:opam.lock.json",
)
use_repo(opam, "opam")
```

A set comes from a `<name>.opam` file with a `<name>.opam.locked` beside it. `dx generate --apply` writes missing `.opam.locked` files and adds new `depends:` packages without moving the others.

- A missing or invalid `.opam.locked` fails the commands. Delete it and run `dx generate --apply`, or run `opam lock`.
- `--apply <set>` moves every package as far as the constraints allow, within the packages rules_dx pins.
- `dx update <set>:<package> <version>` edits the one literal constraint in `depends:`, keeping operator and filters. Add `--apply` to move it.
- `dx security` and `dx license` leave out the compiler and dune.

## swiftpm

```starlark
swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
swiftpm.lock(
    name = "swiftpkg",
    lock = "//:swiftpm.lock.json",
)
use_repo(swiftpm, "swiftpkg")
```

- The manifest is `Package.swift` beside the lock; `Package.resolved` is locked too. Local packages must be inside that folder or given by an absolute path.
- `dx update --apply <set>:<package> <version>` edits the `from:` or `exact:` version. Name the package by identity (`swift-log`) or URL (`github.com/apple/swift-log`). Packages pinned by `branch:`, `revision:` or `path:` are refused.
- Commands fail on an invalid `Package.resolved`. Run `swift package resolve` with Swift 5.6 or newer.
- Packages from a Swift registry or private Git host are unassessed.

## hex

```starlark
hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
hex.lock(
    name = "hex",
    lock = "//:hex.lock.json",
)
use_repo(hex, "hex")
```

- The set reads `mix.exs` and `mix.lock` beside the lock.
- `--apply <set>:<package>` updates just that package; add a version to edit `mix.exs`.

## cabal

```starlark
cabal = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
cabal.lock(
    name = "hackage",
    lock = "//third_party:cabal.lock.json",
)
use_repo(cabal, "hackage")
```

- The manifest is `cabal.project` beside the lock. `cabal.project.freeze` is locked too.
- One lock covers every platform with a GHC; platforms the packages don't support are left out.
- `--apply <set>:<package>` moves just that package as far as the others allow. With a version it rewrites the `build-depends` bound first. An `index-state:` still limits versions.

## ansible

```starlark
ansible = use_extension("@rules_dx//ansible:extensions.bzl", "ansible")
ansible.lock(
    name = "ansible_collections",
    lock = "//:ansible.lock.json",
)
use_repo(ansible, "ansible_collections")
```

- `requirements.yml` sits beside the lock. Each collection needs an exact `version`, and dx doesn't resolve collection dependencies, so list them too.
- The resolver does not move versions, so there is no `<set>:<package>`.
- A collection is `@ansible_collections//ansible.posix`, and `@<set>//:collections` is all of them. See [Ansible imports](generate.md#ansible-imports).
- No advisory source.

## bicep

```starlark
bicep = use_extension("@rules_dx//bicep:extensions.bzl", "bicep")
bicep.lock(
    name = "bicep",
    lock = "//infra:bicep.lock.json",
)
use_repo(bicep, "bicep")
```

The manifests are the `*.bicep` files beside the lock. To move a module, edit its tag and run `dx update --apply <set>` or `dx generate --apply`; one module takes one tag per set. A module is `@bicep//mcr.microsoft.com/bicep/avm/res/storage/storage-account`. There is no advisory source.

## terraform

```starlark
terraform = use_extension("@rules_dx//terraform:extensions.bzl", "terraform")
terraform.lock(
    name = "providers",
    lock = "//infra:terraform.lock.json",
)
use_repo(terraform, "providers")
```

The manifests are the `*.tf` and `*.tf.json` files beside the lock. To move a provider, edit its `version` constraint and run `dx update --apply <set>`. `dx security` checks providers from the Terraform and OpenTofu registries against Go advisories.

## apt

```starlark
apt = use_extension("@bazel_linux_packages//apt:extensions.bzl", "apt")
apt.ubuntu(
    name = "sysroot",
    architectures = ["amd64"],
    lockfile = "//sysroot:ubuntu.lock.json",
    packages = ["libc6-dev"],
    suites = ["jammy", "jammy-security", "jammy-updates"],
    uri = "https://snapshot.ubuntu.com/ubuntu/20261227T000000Z",
)
use_repo(apt, "sysroot")
```

- To move packages, change the date in `uri` and run `bazel run @<set>//:lock`. `dx update` leaves apt locks alone.
- `dx security` uses Ubuntu security notices for 20.04, 22.04 and 24.04. Keep one release per set. Unfixed problems and Pro-only fixes aren't reported.

## powershell

```starlark
powershell = use_extension("@rules_dx//powershell:extensions.bzl", "powershell")
powershell.lock(
    name = "psgallery",
    lock = "//:powershell.lock.json",
)
use_repo(powershell, "psgallery")
```

`PSGallery.requirements.psd1` sits beside the lock and names an exact version per module. There is no `<set>:<package>` and no advisory source.
