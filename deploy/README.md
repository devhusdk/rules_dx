# Deploy rules

Publish what you build to a package registry, a container registry, a GitHub
release or a local archive.

## Quick start

A deploy rule wraps a target you already build. Put it next to that target:

```starlark
load("@rules_dx//deploy:defs.bzl", "archive_deploy")

archive_deploy(
    name = "tasks_deploy",
    app = ":tasks",
)
```

```sh
dx deploy //app:tasks_deploy
```

This writes `tasks_deploy.tar.gz` and its `.sha256` into the workspace root.
Nothing leaves your machine.

For a rule that publishes somewhere, the same command is a dry run. To publish,
add `--apply` and set the rule's credentials and `<X>_APPROVED=1` in your shell:

```sh
NPM_PUBLISH_APPROVED=1 NPM_API_TOKEN=... dx deploy --apply //pkg:npm_demo
```

See [`dx deploy`](../docs/cli/commands/deploy.md) for every flag.

## Rules

| Publishes to          | Rule                                                                           |
| --------------------- | ------------------------------------------------------------------------------ |
| Maven                 | [`maven_deploy`](#maven_deploy)                                                |
| npm                   | [`npm_deploy`](#npm_deploy)                                                    |
| Cloudflare Pages      | [`cloudflare_pages_deploy`](#cloudflare_pages_deploy)                          |
| Local archive         | [`archive_deploy`](#archive_deploy), [`consumer_archive`](#consumer_archive)   |
| crates.io             | [`crates_deploy`](#crates_deploy)                                              |
| Hex                   | [`hex_deploy`](#hex_deploy)                                                    |
| RubyGems              | [`rubygems_deploy`](#rubygems_deploy)                                          |
| GitHub releases       | [`github_deploy`](#github_deploy)                                              |
| Homebrew tap          | [`homebrew_tap_deploy`](#homebrew_tap_deploy)                                  |
| Linux packages        | [`linux_package_deploy`](#linux_package_deploy)                                |
| pub.dev               | [`pub_deploy`](#pub_deploy)                                                    |
| NuGet                 | [`nuget_deploy`](#nuget_deploy)                                                |
| CPAN                  | [`cpan_deploy`](#cpan_deploy)                                                  |
| Conan                 | [`conan_deploy`](#conan_deploy)                                                |
| Hackage               | [`hackage_deploy`](#hackage_deploy)                                            |
| LuaRocks              | [`luarocks_deploy`](#luarocks_deploy)                                          |
| Container registry    | [`oci_image_from_binary`](#oci_image_from_binary), [`oci_deploy`](#oci_deploy) |
| Octopus Deploy        | [`octopus_deploy`](#octopus_deploy)                                            |
| PyPI                  | [`pypi_deploy`](#pypi_deploy)                                                  |
| Helm chart repository | [`helm_chart_deploy`](#helm_chart_deploy)                                      |
| opam                  | [`opam_deploy`](#opam_deploy)                                                  |
| Packagist             | [`packagist_deploy`](#packagist_deploy)                                        |
| PowerShell Gallery    | [`powershell_gallery_deploy`](#powershell_gallery_deploy)                      |
| Ansible Galaxy        | [`ansible_galaxy_deploy`](#ansible_galaxy_deploy)                              |
| Bicep registry        | [`bicep_registry_deploy`](#bicep_registry_deploy)                              |

A release can also carry [a package list](#sbom), [`resources`](#resources) and
[debug symbols](../cc/README.md#debug-symbols).

## How every rule works

`dx deploy <label>` builds, stages, checks and prints what it would publish. It
uploads nothing and needs no credentials, though the
[API check](#public-api-compatibility) reads earlier releases. `--apply`
publishes. dx never sets the `*_APPROVED=1` variables; you or
`reusable-release.yml` do. A plain `bazel run` publishes only with
`DX_DEPLOY_LIVE=1`.

A dry run writes into the workspace root, or into one directory you pass after
`--` (not for `cloudflare_pages_deploy`). Files left in the workspace root count
as part of your change, and `dx lint` stops on one that is too large.

A live run refuses when a credential or the approval variable is missing, or
when the version is a placeholder (`0.0.0` or `0.0.0-dryrun`). The sections
below only list other reasons.

Exit codes: `0` staged or published, `1` any failure or refusal. A failed
`npm publish` or Wrangler upload exits with that tool's code.

`git` and the tools a section says it needs come from your `PATH`. Everything
else comes with rules_dx. Publisher tools run with a cleared environment, get
secrets through environment, stdin or a temp file (never the command line), and
have tokens redacted from their output.

### Common attributes

- `build_mode`: `debug`, `dev` or `release` (default).
- `version`, where optional: empty publishes the version in your package file.
  If you set it, it must match.
- `package`, where present: the published name. Defaults to `name`.
- `size_budget`: such as `25MB` (`B`, `KB`, `MB`, `GB`). The build fails when
  the published files are larger.
- `sbom`: options for the [package list](#sbom).
- `tags`, `visibility`, `testonly`, `target_compatible_with`: passed to every
  target the macro makes.

`homebrew_tap_deploy` takes neither `size_budget` nor `sbom`.

## maven_deploy

One jar and its pom to Maven Central.

```starlark
load("@rules_dx//deploy:defs.bzl", "maven_deploy")

maven_deploy(
    name = "maven_demo",
    group = "com.example",
    jar = ":maven_demo_lib",
    pom = "maven_demo-0.0.0.pom",
)
```

- `jar`, `pom` (name ends in `.pom`), `group`: required. `artifact` defaults to
  `name`.
- `sources`, `javadoc`: one `.jar` each. Central needs both, so a live run
  refuses without them.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).

The pom must match `group`, `artifact` and `version` and have the fields Central
requires. The error names what is missing.

The dry run stages a Maven repository with checksums under `<artifact>-repo/`
and prints `signed: yes|no`. To sign, set `MAVEN_GPG_KEY` (ASCII-armored secret
key) and `MAVEN_GPG_PASSPHRASE`.

To publish you need a Central Portal account with a verified namespace:

```sh
MAVEN_PUBLISH_APPROVED=1 MAVEN_USERNAME=... MAVEN_PASSWORD=... \
MAVEN_GPG_KEY=... MAVEN_GPG_PASSPHRASE=... \
dx deploy --apply //pkg:maven_demo
```

The upload stays a draft until you publish it in the Portal. A live run also
refuses `-SNAPSHOT` versions, and unsigned uploads unless
`MAVEN_ALLOW_UNSIGNED=1` (the Portal rejects them anyway).

## npm_deploy

Pack files into a tarball and publish it to an npm registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "npm_deploy")

npm_deploy(
    name = "npm_demo",
    srcs = ["npm_demo/package.json"],
    package = "npm-demo",
)
```

- `srcs`: required, including `package.json`.
- `package`: `name` or `@scope/name`.
- `dist_tag`: default `latest`. `registry_url`: default
  `https://registry.npmjs.org`.
- `access`: `public` (default) or `restricted`, which needs a scope.
- `provenance`: `required` (default for public, needs npmjs.org and a CI OIDC
  identity) or `none` (default for restricted).
- `api_compat`, `api_baseline`.

Live: `NPM_PUBLISH_APPROVED=1`, `NPM_API_TOKEN`. Every run refuses when
`NPM_PUBLISH_DRY_RUN` is set; leave out `--apply` instead.

## cloudflare_pages_deploy

Publish a static site to an existing Cloudflare Pages project with a pinned
Wrangler.

```starlark
load("@rules_dx//deploy:defs.bzl", "cloudflare_pages_deploy")

cloudflare_pages_deploy(
    name = "site_deploy",
    account_id = "0123456789abcdef0123456789abcdef",
    project = "my-site",
    branch = "feature/x",
    production_branch = "main",
    site = ":bundle",
)
```

- `account_id` (32 hex characters), `project` (must exist): required.
- `branch`, `production_branch`: required. Equal values deploy to production,
  anything else is a preview.
- `site`: one directory, such as a `javascript_web_bundle`. Leave it out to name
  a folder at deploy time:

  ```sh
  dx docs
  dx deploy //pkg:site_deploy -- .cache/dx/docs/site
  ```

- `wrangler`: your own executable instead of the pinned one.

The site needs an `index.html` at its root and no `_worker.js`, `functions/` or
`_routes.json`. Projects, DNS and Workers are yours to set up.

The dry run prints the account, project, branch, `intent: preview|production`
and file count.

Live: `CLOUDFLARE_PUBLISH_APPROVED=1` and `CLOUDFLARE_API_TOKEN` with the Pages
edit permission. It prints the deployment id and URL. A live run also refuses
when `CLOUDFLARE_ACCOUNT_ID` differs from `account_id`.

## archive_deploy

One executable as a tarball plus a sha256 file. No credentials.

```starlark
load("@rules_dx//deploy:defs.bzl", "archive_deploy")

archive_deploy(
    name = "tasks_deploy",
    app = ":tasks",
)
```

- `app`: required, one executable. See
  [Programs that need other files](#programs-that-need-other-files).
- `runtime`: [`native_runtime`](#shared-libraries) targets. Their notices go to
  `notices/<name>`.

```sh
bazel build //pkg:tasks_deploy_archive //pkg:tasks_deploy_checksum
dx deploy //pkg:tasks_deploy -- /tmp/out
```

`dx deploy` checks the tarball against its checksum, then copies both.

For a GCC build on Linux, `@rules_dx//cc:gcc_linux_glibc` records the glibc
floor. Example: [shared-rust](../examples/shared-rust/README.md#deploy).

## Programs that need other files

`archive_deploy`, `consumer_archive`, `linux_package_deploy` and
`appimage_package` ship the program file, not what Bazel puts next to it at run
time. If your program needs more, the build fails with
`<app> needs files at run time that the package leaves out: <files>`.

- Ship Python, Java, Node.js and similar programs with
  [`oci_image_from_binary`](#oci_image_from_binary).
- For a compiled program with `data`, list the files in `runtime`, `resources`,
  `extra_files` or the AppImage `data`, and open them where the package puts
  them.

Files from other repositories are only checked when `data` names them.

### Shared libraries

The same rules check every shared library your programs load. Each must be in
the package or part of the OS (`libc`, `libm`, `/usr/lib` on macOS,
`kernel32.dll`):

```text
archiver: tool: not shipped and not a system import: ["libpq.so.5"]
```

Add a [`native_runtime`](#consumer_archive) to `runtime`. Use `app_local` to
ship the library, or `os_supplied` when users install it themselves:

```starlark
load("@rules_dx//deploy:defs.bzl", "archive_deploy", "native_runtime")

native_runtime(
    name = "libpq",
    provides = ["libpq.so.5"],
    redistribution = "os_supplied",
    source = "the libpq5 package",
    version = "16",
)

archive_deploy(
    name = "tool_deploy",
    app = ":tool",
    runtime = [":libpq"],
)
```

For a shipped library, give the program an rpath to it, such as
`-Wl,-rpath,$ORIGIN`. `archive_deploy` lets Windows programs load the Visual
C++ runtime without a setting, but Windows does not include it: ship it or tell
users to install the Redistributable. `consumer_archive` requires one or the
other.

## consumer_archive

One tar.gz or zip for end users: the app, its runtime files, resources, a
`NOTICE`, an `IDENTITY.txt` and a sha256 file. It only builds files.

```starlark
load("@rules_dx//deploy:defs.bzl", "consumer_archive")

consumer_archive(
    name = "ledger_release",
    app = ":ledger",
    min_runtime = "glibc-2.34",
    notice = "NOTICE",
    platforms = ["linux_x86_64"],
    resources = [":runtime"],
)
```

```sh
bazel build //pkg:ledger_release //pkg:ledger_release_checksum
```

- `app`, `notice` (one file), `min_runtime` (such as `glibc-2.34`): required.
- `license_file`: stored as `LICENSE`.
- `platforms`: one [platform](../platforms/README.md). Default: the one you
  build for.
- `linkage`: `dynamic` (default) or `static`.
- `runtime`: files the app needs, placed at the archive root. Native libraries
  (`.dll`, `.dylib`, `.so`) must come through `native_runtime`.
- `resources`: files under `resources/`, such as a [`resources`](#resources)
  target. Each must sit under a directory named after its target.
- `format`: `tar.gz` (default) or `zip`.
- `check_imports`: `True` by default. `False` skips the shared library check.

A `native_runtime` records where a library comes from and whether it may ship:

```starlark
native_runtime(
    name = "vcruntime",
    srcs = ["vcruntime140.dll"],
    notice = "vcruntime_NOTICE.txt",
    redistribution = "app_local",
    source = "msvc",
    version = "14.3",
)
```

- `redistribution`: `app_local` ships `srcs` and `notice` (required).
  `os_supplied` ships nothing and takes no `srcs`. `build_only` fails the build.
- `version`, `source`: required.
- `provides`: for `os_supplied`, the library names the OS supplies, such as
  `libGL.so.1`. A trailing `*` matches a prefix.

To ship the pinned GCC's `libstdc++` and `libgcc_s`, set
`build --@rules_dx//cc:compiler=gcc` in `.bazelrc` and list both runtimes:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_binary")
load("@rules_dx//deploy:defs.bzl", "consumer_archive")

cc_binary(
    name = "tool",
    srcs = ["tool.cc"],
    features = ["dynamic_libstdcxx"],
    linkstatic = False,
)

consumer_archive(
    name = "tool_release",
    app = ":tool",
    min_runtime = "glibc-2.28",
    notice = "NOTICE",
    runtime = [
        "@rules_dx//cc:gcc_linux_glibc",
        "@rules_dx//cc:gcc_linux_libstdcxx",
    ],
)
```

Set `linkstatic = True` on the `cc_library` targets the app uses, or you must
ship their `.so` files too. More examples:
[Qt packaging](../qt/README.md#packaging) and
[qt-rust](../qt/tests/fixtures/qt_rust/app/BUILD.bazel).

## crates_deploy

Stage a vendor tree and publish a crate to crates.io.

```starlark
load("@rules_dx//deploy:defs.bzl", "crates_deploy")

crates_deploy(
    name = "crates_demo",
    crate = ":crates_demo_crate",
)
```

- `crate`: required, the crate files including `Cargo.toml`.
- `package`, `version`, `api_compat`, `api_baseline`.

Live: `CRATES_PUBLISH_APPROVED=1`, `CRATES_API_TOKEN`. It also refuses
`CRATES_ALLOW_DIRTY=1`.

## hex_deploy

Publish an Elixir or Erlang package to Hex.

```starlark
load("@rules_dx//deploy:defs.bzl", "hex_deploy")

hex_deploy(
    name = "hex_demo",
    srcs = [":hex_demo_package"],
    tool = "mix",
)
```

- `srcs`: required, including `mix.exs` or `rebar.config`.
- `tool`: `mix` (default) or `rebar3`. `package`, `version`.

Live: `HEX_PUBLISH_APPROVED=1`, `HEX_API_TOKEN`, and `mix` or `rebar3` on
`PATH`. `ERL_LIBS`, `ERL_ROOTDIR`, `HEX_HOME` and `MIX_HOME` pass through.

## rubygems_deploy

Build a gem and push it to rubygems.org.

```starlark
load("@rules_dx//deploy:defs.bzl", "rubygems_deploy")

rubygems_deploy(
    name = "rubygems_demo",
    gem = ":rubygems_demo_gem",
)
```

- `gem`: required, a `<gem name>.gemspec` and the files it packs, such as a
  `ruby_library`.
- `ruby`, `ruby_files`: your own Ruby instead of the pinned one.
- `package`, `version`.

The dry run runs `gem build` and checks that the gem packs exactly your sources.

Live: `RUBYGEMS_PUBLISH_APPROVED=1`, `RUBYGEMS_API_TOKEN`.

## github_deploy

Create a draft GitHub Release with your files.

```starlark
load("@rules_dx//deploy:defs.bzl", "github_deploy")

github_deploy(
    name = "github_demo",
    artifacts = [
        ":release_demo_archive",
        ":release_demo_checksum",
    ],
)
```

- `artifacts`: required. Asset names must be unique. An empty list makes a
  notes-only draft.
- `release_tag` (default `v0.0.0-dryrun`), or `tag_from_head = True` to use the
  tag on HEAD.
- `notes`: `commits` (default) or `none`. `notes_file` sets the body and needs
  `notes = "none"`. `notes_diff` appends the diff of paths such as `["api/"]`
  since the previous tag.
- `sign`: `auto` (default), `off` or `required`. Signs each asset with cosign
  when `COSIGN_KEY` (with `COSIGN_PASSWORD`) or a GitHub OIDC token is there.
- `registry_deploys`: `crates_deploy` and `maven_deploy` targets of the same
  release. Adds `gh attestation verify` lines to the body.
- `attach`: `True` (default) also uploads their jar, pom and `.crate` files.
  Publish those first, as `reusable-release.yml` does.
- `go_modules`: module directories that `api_compat` checks. Default: the root
  `go.mod`.
- `api_compat`, `api_baseline`, `sbom`.

The dry run stages `<name>-release/` with `would-run.txt`, and prints asset
sizes of the latest release so you can set a budget.

Live: `GITHUB_PUBLISH_APPROVED=1`, a login (`GH_TOKEN`, `GITHUB_TOKEN` or
`gh auth login`), the tag already pushed, and `GITHUB_REPOSITORY=<owner>/<repo>`
if you set `registry_deploys`. The tags `v0.0.0` and `v0.0.0-dryrun` are refused.

## homebrew_tap_deploy

Render a Homebrew formula from a `github_deploy` release and push it to a tap.

```starlark
load("@rules_dx//deploy:defs.bzl", "homebrew_tap_deploy")

homebrew_tap_deploy(
    name = "tool_tap",
    release = ":github_demo",
    repo = "org/tool",
    tap = "org/homebrew-tap",
    formula = "tool",
)
```

- `release`, `repo`, `tap`: required. The version comes from the release tag.
- `formula` (default `name`), `binary` (default `formula`), `desc`, `homepage`.

Asset names must say the OS (`darwin`, `macos`, `apple` or `linux`) and CPU
(`arm64`, `aarch64`, `x86_64`, `amd64` or `x64`). Other assets are ignored.

The dry run writes the formula under `<name>-tap/` and checks it with `ruby -c`.

Live: `HOMEBREW_TAP_PUBLISH_APPROVED=1`, `HOMEBREW_TAP_API_TOKEN` with write
access to the tap. It commits to the tap's default branch.

## linux_package_deploy

Build `.deb`, `.rpm` and `.apk` packages and attach them to a draft GitHub
Release.

```starlark
load("@rules_dx//deploy:defs.bzl", "linux_package_deploy")

linux_package_deploy(
    name = "demo",
    binary = ":demo_bin",
    extra_files = {":demo_conf": "/etc/demo/demo.conf"},
    formats = ["deb", "rpm"],
    maintainer = "Demo <demo@example.com>",
    version = "1.2.3",
)
```

- `binary`, `version` (starts with a digit): required.
- `formats`: default `["deb", "rpm"]`. Also `apk`.
- `platforms`: `["linux_x86_64"]` or `["linux_arm64"]`.
- `install_path`: default `/usr/bin/<package>`.
- `package`, `maintainer` (`Name <email>`), `description`.
- `extra_files`: file to absolute path, installed `0644`, programs `0755`.
- `runtime`: [`native_runtime`](#shared-libraries) targets, installed next to
  `binary`.
- `release_tag`, `tag_from_head`, `notes`, `notes_file`, `sbom`: as for
  [`github_deploy`](#github_deploy).

`bazel build //pkg:demo_deb` builds one format. Publishing works like
`github_deploy`. `nfpm` does not run on macOS x86_64.

## pub_deploy

Publish a Dart or Flutter package to pub.dev.

```starlark
load("@rules_dx//deploy:defs.bzl", "pub_deploy")

pub_deploy(
    name = "pub_demo",
    srcs = [":pub_demo_package"],
)
```

- `srcs`: required, with `pubspec.yaml` and a `CHANGELOG.md` heading for the
  version.
- `registry_url`: default `https://pub.dev`.
- `package`, `version`, `api_compat`, `api_baseline`.

Live: `PUB_PUBLISH_APPROVED=1`, `PUB_API_TOKEN`, and `dart` (or `flutter`) on
`PATH`.

## nuget_deploy

Push one `.nupkg` to a NuGet source.

```starlark
load("@rules_dx//deploy:defs.bzl", "nuget_deploy")

nuget_deploy(
    name = "nuget_demo",
    nupkg = ":nuget_demo_nupkg",
)
```

- `nupkg`: required. `package` and `version` must match the nuspec.
- `registry_url`: default `https://api.nuget.org/v3/index.json`.
- `api_compat`, `api_baseline`.

Live: `NUGET_PUBLISH_APPROVED=1`, `NUGET_API_TOKEN`. A version already on the
source is skipped and exits 0.

## cpan_deploy

Upload one distribution tarball to PAUSE.

```starlark
load("@rules_dx//deploy:defs.bzl", "cpan_deploy")

cpan_deploy(
    name = "cpan-demo",
    dist = ":cpan_demo_dist",
    package = "Cpan-Demo",
)
```

- `dist`: required, `<Dist>-<version>.tar.gz` with a `META.json` or `META.yml`.
- `package`, `version`: must match the file name.

Live: `CPAN_PUBLISH_APPROVED=1`, `CPAN_API_USER` and `CPAN_API_TOKEN` (your PAUSE
password).

## conan_deploy

Create a Conan recipe and upload it to a remote.

```starlark
load("@rules_dx//deploy:defs.bzl", "conan_deploy")

conan_deploy(
    name = "conan_demo",
    recipe = ":conan_demo_recipe",
    remote = "center2",
    remote_url = "https://center2.conan.io",
)
```

- `recipe` (with `conanfile.py`), `remote`, `remote_url`: required.
- `package`, `version` (needed when the recipe sets none).
- `conan`, `conan_files`: your own conan. The pinned one covers Linux, macOS and
  Windows on x86_64 and arm64.

Live: `CONAN_PUBLISH_APPROVED=1`, `CONAN_LOGIN_USERNAME`, `CONAN_PASSWORD`.

## hackage_deploy

Upload a `cabal sdist` to Hackage.

```starlark
load("@rules_dx//deploy:defs.bzl", "hackage_deploy")

hackage_deploy(
    name = "hackage-demo",
    sdist = ":hackage_demo_sdist",
)
```

- `sdist`: required. `package` and `version` must match its `.cabal` file.

Live: `HACKAGE_PUBLISH_APPROVED=1`, `HACKAGE_API_TOKEN`, and `cabal` on `PATH`.

## luarocks_deploy

Upload a rockspec to LuaRocks.

```starlark
load("@rules_dx//deploy:defs.bzl", "luarocks_deploy")

luarocks_deploy(
    name = "luarocks_demo",
    rockspec = ":luarocks_demo_rockspec",
)
```

- `rockspec`: required, `<package>-<version>.rockspec`. `package` and `version`
  must match it (the `-<revision>` suffix is optional).

Live: `LUAROCKS_PUBLISH_APPROVED=1`, `LUAROCKS_API_TOKEN`, and `luarocks` on
`PATH`.

## Base images

[`oci_image_from_binary`](#oci_image_from_binary) builds on images pinned by
digest. Choose one with `base`:

| `base`   | Image                                 |
| -------- | ------------------------------------- |
| `static` | `gcr.io/distroless/static-debian13`   |
| `cc`     | `gcr.io/distroless/cc-debian13`       |
| `python` | `gcr.io/distroless/python3-debian13`  |
| `java`   | `gcr.io/distroless/java21-debian13`   |
| `node`   | `gcr.io/distroless/nodejs22-debian13` |
| `dotnet` | `mcr.microsoft.com/dotnet/runtime`    |

For [`oci_image`](#oci_image), pull the base yourself in `MODULE.bazel`:

```starlark
bazel_dep(name = "rules_oci", version = "2.3.5")

oci = use_extension("@rules_oci//oci:extensions.bzl", "oci")
oci.pull(
    name = "static_base",
    digest = "sha256:4c2cd1dee442c9a99924a378c7c126fac8fef14771579ef567c3f2bdd7a5122a",
    image = "gcr.io/distroless/static-debian13",
    platforms = [
        "linux/amd64",
        "linux/arm64/v8",
    ],
)
use_repo(
    oci,
    "static_base",
    "static_base_linux_amd64",
    "static_base_linux_arm64_v8",
)
```

## oci_image_from_binary

A container image from one binary, no Dockerfile. Publish it with
[`oci_deploy`](#oci_deploy).

```starlark
load("@rules_dx//deploy:defs.bzl", "oci_deploy", "oci_image_from_binary")

oci_image_from_binary(
    name = "image",
    binary = ":hello",
)

oci_deploy(
    name = "publish",
    image_tar = ":image",
    platforms = ["linux_x86_64"],
)
```

`bazel build //pkg:image` builds it, and `dx run //pkg:image_load` loads it into
your container runtime.

- `binary`: required. A Rust, Go, C++ or Zig binary, or the app a language base
  runs.
- `base`: from [Base images](#base-images). Without it, `static` when the binary
  starts there, else `cc`.
- `platforms`: default `["linux_x86_64"]`. Also `linux_arm64` and the `_musl`
  variants. One of each architecture makes an image index.
- `main`: the file a `python`, `node` or `dotnet` base runs. Default: the
  binary's main file.
- `main_class`: for `java`. Default: the `java_binary`'s.
- `runtime`: `True` replaces the base interpreter with the managed toolchain.
  `dotnet` needs it for ASP.NET Core.
- `structure_tests`: container-structure-test configs that `dx typecheck` runs.
- `tags`, `visibility`, `testonly`.

The binary and its runfiles go under `/app`. Name the musl platforms to link a
Rust binary statically and use the `static` base.

The macro also makes `<name>_binary` and the checks `<image>.format`, `.lint`
and `.typecheck`, where `<image>` is `<name>`, or `<name>_image_<arch>` with
several platforms. Those names and `<image>_quality` are reserved. Turn checks
off with `no-format`, `no-lint` or `no-typecheck`.

The build fails when the image lacks the loader or a library the program needs,
or the architecture differs:

```text
//pkg:image: /app/hello cannot start in the image
  base static: the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello is not in the image
Pick a base that has these files, or link the binary statically.
```

Windows target builds skip image targets.

## oci_image

Choose the layers yourself. This is `rules_oci`'s `oci_image` plus config checks.

```starlark
load("@rules_dx//deploy:defs.bzl", "oci_image")
load("@rules_pkg//pkg:tar.bzl", "pkg_tar")

pkg_tar(
    name = "hello_layer",
    srcs = [":hello"],
    package_dir = "/app",
)

oci_image(
    name = "image",
    base = "@static_base",
    entrypoint = ["/app/hello"],
    structure_tests = ["image_test.yaml"],
    tars = [":hello_layer"],
)
```

`pkg_tar` needs `bazel_dep(name = "rules_pkg", version = "1.4.0")`. The macro
makes `<name>.format`, `<name>.lint` and `<name>.typecheck`; `structure_tests`
run in typecheck. Other attributes go to `rules_oci`.

## oci_deploy

Scan, sign and push one image to a container registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "oci_deploy")

oci_deploy(
    name = "oci_demo",
    image_tar = ":oci_demo_tar",
    platforms = ["linux_x86_64"],
)
```

- `image_tar`: required. A `docker save` or OCI layout `.tar`/`.tar.gz`, or an
  OCI layout directory such as an `oci_image`.
- `platforms`: required, one of `linux_x86_64` or `linux_arm64`.
- `registry`: default `ghcr.io`, may include a path. `repository`: default
  `name` (must be lowercase). `image_tag`: default `latest`.
- `scan`: `fail` (default), `warn` or `off`. Scans with `trivy` from
  `DX_TRIVY_BIN` or `PATH`, offline. Exceptions go in `security.toml`.
- `scan_severity`: `LOW`, `MEDIUM`, `HIGH` (default) or `CRITICAL`.
- `sign`: `auto` (default), `off` or `required`. Signs and attests the SBOM with
  cosign when `COSIGN_KEY` or a GitHub OIDC token is there.
  `COSIGN_REPOSITORY` stores signatures elsewhere.
- `size_budget`, `sbom`.

The dry run stages `<repository>-oci-layout/`, prints the size and the cosign
commands, and runs the scan.

Live: `OCI_PUBLISH_APPROVED=1`, `OCI_API_USER`, `OCI_API_TOKEN`. No `docker`
needed, and only HTTPS registries work. A failing scan with `scan = "fail"` or
missing signing with `sign = "required"` refuses. It prints
`oci_deploy: pushed <registry>/<repository>:<tag>@sha256:...`.

## octopus_deploy

Push a package to Octopus Deploy and create a release.

```starlark
load("@rules_dx//deploy:defs.bzl", "octopus_deploy")

octopus_deploy(
    name = "octopus_demo",
    channel = "Default",
    deploy_to = ["Production"],
    project = "octopus_demo",
    registry_url = "https://octopus.example.com",
    srcs = ":octopus_demo_package",
)
```

- `srcs` (`<package>.<version>.tar.gz`), `project`, `registry_url`: required.
  `OCTOPUS_URL` overrides the URL.
- `channel` (default `Default`), `deploy_to` (environments), `space` (default
  space; `OCTOPUS_SPACE` overrides).
- `package`, `version`.

The dry run stages `<name>-drop/` with `would-run.txt`, the API requests a live
run sends.

Live: `OCTOPUS_PUBLISH_APPROVED=1`, `OCTOPUS_API_TOKEN`. It uploads the package,
creates the release and queues the deployments without waiting. An existing
version fails (`FailIfExists`), also on a rerun after a later step failed.

## pypi_deploy

Upload a wheel, and optionally an sdist, to PyPI with `twine`.

```starlark
load("@rules_dx//deploy:defs.bzl", "pypi_deploy")

pypi_deploy(
    name = "pypi_demo",
    sdist = ":pypi_demo_sdist",
    wheel = ":pypi_demo_wheel",
)
```

- `name`: the distribution name.
- `wheel`: required. Build one with `py_wheel` from `rules_python`.
- `sdist`: `name-version.tar.gz` matching the wheel.
- `registry_url`: default `https://upload.pypi.org/legacy/`.
- `api_compat`, `api_baseline`, and `api_package` (import name, default the
  distribution name) and `api_src` (source directory, needed for
  `api_baseline = "git"`).

The dry run writes `<name>-wheelhouse/` with the files and a
`simple-index/`, and prints which auth it would use.

Live: `PYPI_PUBLISH_APPROVED=1`, `twine` on `PATH`, and either `PYPI_API_TOKEN`
or GitHub trusted publishing (`pypi.org` and `test.pypi.org` only). Trusted
publishing also signs attestations. It must run from a workflow file in your own
repository, not on macOS x86_64 or Windows arm64. `reusable-release.yml` uses
`PYPI_API_TOKEN` and uploads without attestations. `REQUESTS_CA_BUNDLE` passes
through. A version already on PyPI exits 1.

## helm_chart_deploy

Package a `helm_library` and push it to an OCI registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "helm_chart_deploy")

helm_chart_deploy(
    name = "helm_demo",
    chart = ":chart",
    registry = "ghcr.io/acme/charts",
)
```

- `chart` (with `Chart.yaml`), `registry`: required. `repository`: a path below
  it.
- `version`.

The dry run runs `helm lint` and `helm package` with the pinned helm.

Live: `HELM_PUBLISH_APPROVED=1`, `OCI_API_USER`, `OCI_API_TOKEN`.

## sbom

An SBOM (software bill of materials) lists the packages inside what you ship, as
SPDX JSON. Every `*_deploy` macro that ships files, and every `rust_binary`, has
`<name>.sbom`:

```sh
bazel build //pkg:app_release.sbom
```

This writes `app_release.spdx.json`. `dx deploy` builds and stages it,
`github_deploy` uploads it and `oci_deploy` attests it to the image.

Rust crates are found for you. Name the lock files of other languages, or their
packages are missing:

```starlark
github_deploy(
    name = "app_release",
    artifacts = [":app"],
    sbom = {
        "package_name": "app",
        "pnpm_lock": "//web:pnpm-lock.yaml",
        "supplier": "Example Org",
    },
)
```

The options are `package_name`, `supplier` (default `NOASSERTION`), `go_mod`,
`maven_lock`, `pip_lock` and `pnpm_lock` (a file named `pnpm-lock.yaml`).

Turn it off with the tag `no-sbom`. `homebrew_tap_deploy` has none. A
hand-written `deployment` takes a label, such as `sbom = ":app.sbom"`.

## resources

Choose the path of each file in `resources/` of a
[`consumer_archive`](#consumer_archive).

```starlark
load("@rules_dx//deploy:defs.bzl", "resources")

resources(
    name = "runtime",
    mappings = {
        "banner.txt": "banner.txt",
        ":sprites": "images/sprites.bin",
    },
)
```

- `mappings`: required, label to relative path. Each label gives one file.
- `processor`, `processor_args`: a program that writes each file instead of
  copying it. It gets the arguments, the source and the output path.

## opam_deploy

Open a pull request on `ocaml/opam-repository` for one package version.

```starlark
load("@rules_dx//deploy:defs.bzl", "opam_deploy")

opam_deploy(
    name = "opam_demo",
    opam_file = "opam",
    package = "demo",
    version = "1.2.0",
)
```

- `version`, `opam_file` (named `opam`): required. `package`.

The dry run lints the file and prints its target path.

Live: `OPAM_PUBLISH_APPROVED=1`, `OPAM_API_TOKEN` (a GitHub token that can fork
and open pull requests). A rerun updates the open pull request.

## packagist_deploy

Ask Packagist to update a package after you push its git tag.

```starlark
load("@rules_dx//deploy:defs.bzl", "packagist_deploy")

packagist_deploy(
    name = "packagist_demo",
    composer_json = "composer.json",
    package = "acme/demo",
    repository_url = "https://github.com/acme/demo",
)
```

- `package` (`vendor/name`, matching `composer.json`), `composer_json`,
  `repository_url` (as registered): required.

Live: `PACKAGIST_PUBLISH_APPROVED=1`, `PACKAGIST_USERNAME`,
`PACKAGIST_API_TOKEN`.

## powershell_gallery_deploy

Publish a module to the PowerShell Gallery.

```starlark
load("@rules_dx//deploy:defs.bzl", "powershell_gallery_deploy")

powershell_gallery_deploy(
    name = "tasks_deploy",
    module = ":tasks_module",
    package = "Tasks",
)
```

- `module`: required, the files including `<package>.psd1`.
- `version`: defaults to `ModuleVersion`.

The dry run writes `<name>.<version>.nupkg`.

Live: `PSGALLERY_PUBLISH_APPROVED=1`, `PSGALLERY_API_KEY`.

## ansible_galaxy_deploy

Build and publish an Ansible collection.

```starlark
load("@rules_dx//deploy:defs.bzl", "ansible_galaxy_deploy")

ansible_galaxy_deploy(
    name = "tasks_deploy",
    collection = ":tasks_collection",
    package = "acme.tasks",
)
```

- `collection`: required, the files including `galaxy.yml`.
- `package`: `namespace.name`. `version`.
- `server_url`: default `https://galaxy.ansible.com/`.

The dry run writes `<namespace>-<name>-<version>.tar.gz`. Not available on macOS
x86_64.

Live: `ANSIBLE_GALAXY_PUBLISH_APPROVED=1`, `ANSIBLE_GALAXY_TOKEN`.

## bicep_registry_deploy

Publish a Bicep module to a registry such as Azure Container Registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "bicep_registry_deploy")

bicep_registry_deploy(
    name = "storage_deploy",
    module = "storage.bicep",
    package = "bicep/storage",
    registry = "example.azurecr.io",
    version = "1.0.0",
)
```

- `module`, `registry` (host only), `version`: required.
- `deps`: `bicep_library` targets and files the module uses. No
  `bicepconfig.json`; the rule writes its own.
- `package`: lowercase path in the registry.

The dry run writes the compiled JSON. Not available on macOS x86_64.

Live: `BICEP_REGISTRY_PUBLISH_APPROVED=1`, `AZURE_TENANT_ID`,
`AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`. For a host other than the ones Bicep
already trusts (`*.azurecr.io`), set `BICEP_TRUSTED_REGISTRIES`.

## Registries released by tag

These have no deploy rule. Push a git tag, and add `github_deploy` with that
`release_tag` if you also want a GitHub release.

- Go: push `vX.Y.Z`.
- Julia: push the tag, then comment `@JuliaRegistrator register` on the commit.
- Swift: push a semver tag such as `1.2.0`.
- dub: push a semver tag such as `v1.2.0`.

For PHP, run `composer validate`, push a tag, then `packagist_deploy`.

## Public API compatibility

`crates_deploy`, `maven_deploy`, `npm_deploy`, `pypi_deploy`, `nuget_deploy`,
`pub_deploy` and `github_deploy` compare the public API with the highest earlier
release and list breaking changes.

- `api_compat`: `fail` (default) refuses breaking changes unless the major
  version goes up. `warn` prints them. `off` skips the check.
- `api_baseline`: `registry` (default) compares with the published version,
  `git` with the highest earlier `v*` tag.

A first release passes, and a release that can't be fetched is skipped with a
reason. If the tool itself fails, such as on code that doesn't compile, `fail`
still refuses. griffe reads Python 3.12 source; if it prints `could not check`
for a module, compare it by hand and deploy with `warn`.

| Rule                 | Tool                       |
| -------------------- | -------------------------- |
| `crates_deploy`      | cargo-semver-checks        |
| `maven_deploy`       | japicmp                    |
| `npm_deploy`         | api-extractor              |
| `pypi_deploy`        | griffe                     |
| `nuget_deploy`       | Microsoft.DotNet.ApiCompat |
| `pub_deploy`         | dart_apitool               |
| `github_deploy` (Go) | apidiff                    |
