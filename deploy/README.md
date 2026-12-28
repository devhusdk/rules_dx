# Deploy rules

Use these rules to publish what you build to a package registry, a container
registry, a GitHub release or a local archive.

## Quick start

A deploy rule wraps a target you already build. A target is one thing Bazel
builds. A label names it: `//app:tasks` is the target `tasks` in the `app`
directory. Add the rule to `app/BUILD.bazel`, the file that declares `tasks`:

```starlark
load("@rules_dx//deploy:defs.bzl", "archive_deploy")

archive_deploy(
    name = "tasks_deploy",
    app = ":tasks",
)
```

Run it:

```sh
dx deploy //app:tasks_deploy
```

This writes `tasks_deploy.tar.gz` and `tasks_deploy.tar.gz.sha256` into the
workspace root. Nothing leaves your machine.

For a rule that publishes to a registry, the same command is a dry run.
Publish with `dx deploy --apply <label>`, the credentials and an
`<X>_APPROVED=1` variable in your shell. Each rule's section names them. The
[`dx deploy`](../docs/cli/commands/deploy.md) page lists every flag.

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

Files that ship with a release: [the package list](#sbom), which every rule
writes for you, [`resources`](#resources), and the
[debug symbols](../cc/README.md#debug-symbols) of a native binary.

## Dry run and publish

`dx deploy <label>` builds the target and runs a dry run. The dry run
stages, checks and prints what it would publish. It uploads nothing and needs
no credentials. The [API check](#public-api-compatibility) reads earlier
releases from the registry.

`dx deploy --apply <label>` publishes. Each rule still needs its own
`<X>_APPROVED=1` variable and credentials. dx never sets them: you set them in
your shell, and CI sets them in `reusable-release.yml`. A plain `bazel run`
of a deploy target publishes only with `DX_DEPLOY_LIVE=1`.

## Attributes every rule takes

`size_budget` is optional, such as `25MB`. Use a decimal `B`, `KB`, `MB` or
`GB` amount. Every `*_deploy` macro takes it except `homebrew_tap_deploy`. The
build fails when the published files together are larger, and prints both sizes
in bytes. Leave it out for no budget.

`sbom` is optional. It sets options for the [package list](#sbom) that the macro
writes, such as `sbom = {"supplier": "Example Org"}`. Every `*_deploy` macro
takes it except `homebrew_tap_deploy`. `dx deploy` prints `SBOM of <label>: <file> <n> packages`.

Every `*_deploy` macro ends with the same four attributes: `tags`,
`visibility`, `testonly` and `target_compatible_with`. Each one is passed on
to the `deployment` target and to every helper target the macro makes, such
as the `_config`, `_pack` and archive targets.

## maven_deploy

Use `maven_deploy` to publish one jar and its pom to Maven Central.

```starlark
load("@rules_dx//deploy:defs.bzl", "maven_deploy")

maven_deploy(
    name = "maven_demo",
    group = "com.example",
    jar = ":maven_demo_lib",
    pom = "maven_demo-0.0.0.pom",
)
```

- `jar`, `pom`: required. The files to upload. The name of the pom must end in
  `.pom`.
- `group`: required. The Maven group id.
- `artifact`: defaults to `name`.
- `sources`, `javadoc`: optional. One `.jar` each, staged as
  `<artifact>-<version>-sources.jar` and `-javadoc.jar`. Central needs both,
  so a live upload refuses before any network call when one is missing. A
  dry run works without them and prints `sources: yes|no` and
  `javadoc: yes|no`. Central accepts a jar that holds only a README.
- `version`: empty by default, which publishes the version in the pom. When
  you set it, it must equal the pom's `<version>`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).

The pom must match `group`, `artifact` and `version`. `groupId` may come
from `parent`. `packaging` must be absent or `jar`. The pom also needs
`name`, `description`, `url`, `licenses/license/name`,
`developers/developer`, `scm/url`, `scm/connection` and
`scm/developerConnection`. The error names every missing field.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:maven_demo
```

The dry run checks the pom and stages a local Maven repository under
`<artifact>-repo/`. Next to the jar and the pom it writes:

- `.md5`, `.sha1`, `.sha256` and `.sha512` files with bare lowercase hex.
- `.asc` signatures when `MAVEN_GPG_KEY` is set.
- `maven-metadata.xml` one level up.

The output ends with `signed: yes` or `signed: no`.

To sign, set these in your shell:

- `MAVEN_GPG_KEY`: an ASCII-armored OpenPGP secret key. Ed25519 is
  recommended. dx uses the signing subkey when the key has one.
- `MAVEN_GPG_PASSPHRASE`: unlocks `MAVEN_GPG_KEY`.

Before you publish, you need:

- A Central Portal account with a verified namespace.
- A Portal user token for `MAVEN_USERNAME` and `MAVEN_PASSWORD`.

Publish:

```sh
MAVEN_PUBLISH_APPROVED=1 \
MAVEN_USERNAME=... MAVEN_PASSWORD=... \
MAVEN_GPG_KEY=... MAVEN_GPG_PASSPHRASE=... \
dx deploy --apply //pkg:maven_demo
```

This builds the same signed repository, zips it without
`maven-metadata.xml`, and uploads it to the Central Portal Publisher API at
`https://central.sonatype.com/api/v1/publisher/` with
`publishingType=USER_MANAGED`. The output names the deployment id. The
deployment stays a draft until you validate and publish it in the Central
Portal. The Portal rejects unsigned bundles. It also rejects a version that
is already published, after the deployment id is printed.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`, or ends in `-SNAPSHOT`.
- `MAVEN_USERNAME` or `MAVEN_PASSWORD` is missing.
- `MAVEN_PUBLISH_APPROVED=1` is missing.
- `MAVEN_GPG_KEY` is missing and `MAVEN_ALLOW_UNSIGNED=1` is not set.
- `MAVEN_GPG_PASSPHRASE` is set without `MAVEN_GPG_KEY`.
- `MAVEN_GPG_KEY` is not an armored secret key, or `MAVEN_GPG_PASSPHRASE`
  does not unlock it.
- The Portal rejects the credentials (HTTP 401 or 403).
- The pom is missing Central fields or does not match the coordinates.

## npm_deploy

Use `npm_deploy` to pack files into an npm tarball and publish it to an npm
registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "npm_deploy")

npm_deploy(
    name = "npm_demo",
    srcs = ["npm_demo/package.json"],
    package = "npm-demo",
)
```

- `package`: the npm package name, `name` or `@scope/name`. Defaults to `name`.
- `srcs`: required. Files to pack. They must include `package.json`.
- `dist_tag`: the dist-tag. Defaults to `latest`.
- `registry_url`: defaults to `https://registry.npmjs.org`.
- `access`: `public` or `restricted`. Defaults to `public`. `restricted`
  needs a scoped package.
- `provenance`: `required` or `none`. Defaults to `required` for `public`
  and `none` for `restricted`. `required` needs `access = "public"` and
  `registry.npmjs.org`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).

Check it first. This needs no credentials:

```sh
dx deploy //pkg:npm_demo
```

The dry run stages the tarball and a local feed. It does not run `npm`.

Before you publish, you need:

- An `NPM_API_TOKEN` from the registry.
- For `provenance = "required"`, a CI OIDC identity
  (`ACTIONS_ID_TOKEN_REQUEST_URL` or `SIGSTORE_ID_TOKEN`).

Publish:

```sh
NPM_PUBLISH_APPROVED=1 NPM_API_TOKEN=... \
dx deploy --apply //pkg:npm_demo
```

If the version is already published, `npm publish` fails. When `npm` fails,
the run exits with npm's own code.

A live run refuses, with exit code 1, when:

- `NPM_API_TOKEN` is missing, or holds whitespace or control characters.
- `NPM_PUBLISH_APPROVED=1` is missing.
- The version is `0.0.0` or `0.0.0-dryrun`.
- `provenance` is `required` and there is no CI OIDC identity.

Every run refuses when `NPM_PUBLISH_DRY_RUN` is set. For a dry run, leave out
`--apply`.

## cloudflare_pages_deploy

Use `cloudflare_pages_deploy` to publish a static site to an existing
Cloudflare Pages project. It uses a pinned Wrangler, the Cloudflare CLI, that
Bazel builds for you.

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

- `site`: optional. One directory, such as a `javascript_web_bundle`. Leave it
  out to publish a folder that you name when you deploy.
- `account_id`: required. 32 lowercase hex characters.
- `project`: required. The Pages project name. The project must already
  exist.
- `branch`: required. When it equals `production_branch`, the deploy goes to
  production. Any other branch is a preview.
- `production_branch`: required. Set it to the production branch configured
  on the Pages project.
- `wrangler`: optional. Defaults to the pinned Wrangler in rules_dx with its
  own Node runtime. Set it to your own executable target to override. dx
  never uses `npx` from your machine.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

The rule does not create projects or set up DNS, Workers or Pages Functions.
The site needs an `index.html` at its root. A site that contains
`_worker.js`, `functions/` or `_routes.json` fails the check.

Check it first. This needs no token and uploads nothing:

```sh
dx deploy //pkg:site_deploy
```

The dry run builds the site and checks the files, the account, the project
and the branch. It prints:

```text
cloudflare_pages_deploy: checked my-site (branch feature/x, preview, build_mode: release); nothing uploaded
  account: 0123456789abcdef0123456789abcdef
  project: my-site
  branch: feature/x
  intent: preview
  files: 12 (48213 bytes)
  publish: CLOUDFLARE_PUBLISH_APPROVED=1 with CLOUDFLARE_API_TOKEN, then dx deploy --apply
```

Publish:

```sh
CLOUDFLARE_PUBLISH_APPROVED=1 \
CLOUDFLARE_API_TOKEN=... \
dx deploy --apply //pkg:site_deploy
```

The token needs the Cloudflare Pages edit permission. dx reads it only on a
live run and never writes it into the build. Wrangler runs without prompts,
telemetry or project discovery. On success it prints:

```text
cloudflare_pages_deploy: deployed my-site (branch feature/x, preview, build_mode: release)
  account: 0123456789abcdef0123456789abcdef
  project: my-site
  branch: feature/x
  intent: preview
  files: 12 (48213 bytes)
  deployment: <deployment id>
  url: https://<hash>.my-site.pages.dev
```

To publish the site that `dx docs` builds, leave `site` out and name the
folder after `--`. A relative folder starts from where you run the command:

```sh
dx docs
dx deploy //pkg:site_deploy -- .cache/dx/docs/site
```

The run is refused when `CLOUDFLARE_PUBLISH_APPROVED=1` is missing, when
you pass arguments to a target that sets `site`, when a target without `site`
does not get exactly one folder, or when `CLOUDFLARE_ACCOUNT_ID` is set to
a value other than `account_id`.

When Wrangler fails, the run exits with Wrangler's own code and prints its
output with the token removed. Any other failure or refusal exits 1.

## archive_deploy

Use `archive_deploy` to package one executable as a tarball plus a sha256
file. It needs no credentials.

```starlark
load("@rules_dx//deploy:defs.bzl", "archive_deploy")

archive_deploy(
    name = "tasks_deploy",
    app = ":tasks",
)
```

- `app`: required. One executable target. The tarball holds only the app and
  the libraries in `runtime`, so the build fails when the app
  [needs other files](#programs-that-need-other-files).
- `runtime`: [`native_runtime`](#shared-libraries) targets for the shared
  libraries the app needs. A library ships beside the app and its notice as
  `notices/<name>`. Defaults to `[]`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Build the files only:

```sh
bazel build //pkg:tasks_deploy_archive //pkg:tasks_deploy_checksum
```

`<name>_archive` builds `<name>.tar.gz` and `<name>_checksum` builds
`<name>.tar.gz.sha256`.

Copy both into the workspace root, or into one directory you name:

```sh
dx deploy //pkg:tasks_deploy
dx deploy //pkg:tasks_deploy -- /tmp/out
```

The run checks the tarball against its checksum before it copies. `--apply`
does the same, because there is nothing to upload.

For an app built with GCC on Linux, `@rules_dx//cc:gcc_linux_glibc` is an
`os_supplied` runtime that records the pinned glibc floor. The
[`consumer_archive`](#consumer_archive) section explains runtimes.

Example: [shared-rust](../examples/shared-rust/README.md#deploy).

## Programs that need other files

`archive_deploy`, `consumer_archive`, `linux_package_deploy` and
`appimage_package` copy the program file, not the files Bazel puts beside it
when it runs. A `python_binary` needs its interpreter and sources, and a
program with `data` needs those files. When the package would leave such files
out, the build fails with
`<app> needs files at run time that the package leaves out: <files>`.

- Package a Python, Java, Node.js or similar program with
  [`oci_image_from_binary`](#oci_image_from_binary), which ships all its files.
- For a compiled program with `data`, list the files in `runtime`,
  `resources`, `extra_files` or the AppImage `data`, and open them at the path
  where the package puts them.

The check does not cover files that come from another repository unless
`data` names them.

### Shared libraries

The same four rules read which shared libraries the packaged programs and
libraries load. Each one must be in the package or be part of every supported
Linux, macOS or Windows, such as `libc`, `libm`, `/usr/lib` on macOS and
`kernel32.dll`. Otherwise the build fails and names the library:

```text
archiver: tool: not shipped and not a system import: ["libpq.so.5"]
```

Add a `native_runtime` target for the library to `runtime`. Ship the library
with `app_local`, or use `os_supplied` when the user installs it another way:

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

The [`consumer_archive`](#consumer_archive) section lists the attributes of
`native_runtime`. For a library that ships, link the program with an rpath to
the folder where the package puts it, such as `-Wl,-rpath,$ORIGIN`.

`archive_deploy` lets Windows programs load the Visual C++ runtime
(`vcruntime140.dll`, `msvcp140.dll`) without a setting, because most C++ and
Rust programs need it. Windows does not include it. Ship it through `runtime`,
or tell users to install the Visual C++ Redistributable. `consumer_archive`
fails when it is neither shipped nor `os_supplied`.

## consumer_archive

Use `consumer_archive` to ship an app to end users as one tar.gz or zip. The
archive holds the app, the files it needs at run time, resources, a `NOTICE`
and an `IDENTITY.txt`, plus a sha256 file. It only builds files. There is no
deploy run.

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

Build it:

```sh
bazel build //pkg:ledger_release //pkg:ledger_release_checksum
```

`<name>` builds `<name>.<format>` and `<name>_checksum` builds
`<name>.<format>.sha256`. The app has mode 0755 and every other file mode
0644, in both formats.

- `app`: required. One executable target, stored at the archive root. The
  build fails when it [needs other files](#programs-that-need-other-files)
  that neither `runtime` nor `resources` lists.
- `min_runtime`: required. A non-empty requirement such as `glibc-2.34`.
- `notice`: required. Exactly one file, stored as `NOTICE`.
- `license_file`: optional. Exactly one file, stored as `LICENSE`.
- `platforms`: one [platform name](../platforms/README.md) or platform label.
  The app, runtime and resources build for it, and its os and cpu go into
  `IDENTITY.txt`. The os is `linux`, `macos` or `windows` and the cpu
  `x86_64` or `aarch64`. Defaults to the platform you build for.
- `linkage`: `static` or `dynamic`. Defaults to `dynamic`.
- `runtime`: files the app needs at run time. Each lands at the archive root
  under its own file name, mode 0644. Native libraries (`.dll`, `.dylib`,
  `.so` or `.so.<n>`) must come through a `native_runtime` target. A
  plain file with such a name fails the build. Defaults to `[]`.
- `format`: `tar.gz` or `zip`. Defaults to `tar.gz`.
- `resources`: targets whose files land under `resources/`, such as a
  [`resources`](#resources) target. Each file must sit under a directory
  named after its target. Defaults to `[]`.
- `check_imports`: defaults to `True`. See below.
- `tags`: Bazel tags for every target the macro makes.
- `target_compatible_with`: platform constraints. An archive for another OS
  or CPU is skipped instead of built.

`IDENTITY.txt` lists `name`, `arch`, `os`, `linkage` and `min_runtime`.
Then it has one sorted `runtime: <name> <version> <redistribution>` line per
`native_runtime` target in `runtime`.

A `native_runtime` target records where a library comes from and whether
it may ship:

```starlark
load("@rules_dx//deploy:defs.bzl", "native_runtime")

native_runtime(
    name = "vcruntime",
    srcs = ["vcruntime140.dll"],
    notice = "vcruntime_NOTICE.txt",
    redistribution = "app_local",
    source = "msvc",
    version = "14.3",
)
```

- `redistribution`: required. `app_local` ships `srcs` at the archive root
  and `notice` as `notices/<name>`. `os_supplied` ships nothing and needs
  empty `srcs`. `build_only` fails the build.
- `version` and `source`: required and non-empty.
- `notice`: required for `app_local`. The `notice` output group carries it,
  so a `filegroup(output_group = "notice")` can feed a wheel's
  `extra_distinfo_files`.
- `provides`: only for `os_supplied`. Library names the OS supplies for this
  runtime, such as `libGL.so.1`. A trailing `*` matches any name with that
  prefix.

The build also checks which libraries the app and each shipped runtime file
load. Each one (ELF `DT_NEEDED`, Mach-O load command, PE import or delay-load import) must be
shipped in the archive, be a system library for that format, or be listed in
an `os_supplied` runtime's `provides`. Otherwise the build fails with
`<member>: not shipped and not a system import: [...]` and says what to add to
`runtime`. Files that are not
binaries are skipped. Set `check_imports = False` to turn the check off.

To ship the pinned GCC's `libstdc++.so.6` and `libgcc_s.so.1`, use
`@rules_dx//cc:gcc_linux_libstdcxx`. It is an `app_local` runtime with the
GCC Runtime Library Exception notice. Turn on GCC in `.bazelrc`:

```text
build --@rules_dx//cc:compiler=gcc
```

Then link the app dynamically and list both runtimes:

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

Set `linkstatic = True` on each `cc_library` the app uses. Without it, the
library becomes a `.so` file of its own that you must ship too.

Examples: [Qt packaging](../qt/README.md#packaging) and
[qt-rust](../qt/tests/fixtures/qt_rust/app/BUILD.bazel).

## crates_deploy

Use `crates_deploy` to stage a crate as a local vendor tree and publish it to
crates.io.

```starlark
load("@rules_dx//deploy:defs.bzl", "crates_deploy")

crates_deploy(
    name = "crates_demo",
    crate = ":crates_demo_crate",
)
```

- `crate`: required. The crate files, including `Cargo.toml`.
- `package`: the crate name. Defaults to `name`.
- `version`: empty by default, which publishes the version in `Cargo.toml`.
  When you set it, it must equal that version.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:crates_demo
```

The dry run checks the staged `Cargo.toml` and stages
`<name>-vendor/vendor/<name>/` and `<name>-vendor/registry/<name>/<version>/`.
It runs `cargo package --list`.

Before you publish, you need:

- A crates.io API token for `CRATES_API_TOKEN`.

Publish:

```sh
CRATES_PUBLISH_APPROVED=1 CRATES_API_TOKEN=... \
dx deploy --apply //pkg:crates_demo
```

If the version is already published, `cargo publish` fails with the
registry's message and the run exits 1.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `CRATES_ALLOW_DIRTY=1` is set.
- `CRATES_API_TOKEN` is missing.
- `CRATES_PUBLISH_APPROVED=1` is missing.

## hex_deploy

Use `hex_deploy` to stage an Elixir or Erlang package and publish it to Hex.

```starlark
load("@rules_dx//deploy:defs.bzl", "hex_deploy")

hex_deploy(
    name = "hex_demo",
    srcs = [":hex_demo_package"],
    tool = "mix",
)
```

- `srcs`: required. The package files, including `mix.exs`, or
  `rebar.config` for `rebar3`.
- `package`: the Hex package name. Defaults to `name`.
- `tool`: `mix` or `rebar3`. Defaults to `mix`.
- `version`: empty by default, which publishes the version in `mix.exs`, or
  the `vsn` in the `.app.src` for `rebar3`. When you set it, it must equal
  that version.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:hex_demo
```

The dry run stages `<name>-hex/package/` and checks the version. It runs
`mix hex.build`, or `rebar3 hex build`, when the tool is on `PATH`, and
prints a skip line when it is not. `mix` also writes
`<name>-hex/<name>-<version>.tar`.

Before you publish, you need:

- `mix` or `rebar3` on `PATH`.
- A Hex API key for `HEX_API_TOKEN`.

Publish:

```sh
HEX_PUBLISH_APPROVED=1 HEX_API_TOKEN=... \
dx deploy --apply //pkg:hex_demo
```

This runs `mix hex.publish --yes`, or `rebar3 hex publish --yes`, in a
staged copy with an empty `HOME`. `HEX_API_TOKEN` is the only credential it
gets. These variables pass through, so point them at the pinned OTP:

- `ERL_LIBS`
- `ERL_ROOTDIR`
- `HEX_HOME`
- `MIX_HOME`

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `HEX_API_TOKEN` is missing.
- `HEX_PUBLISH_APPROVED=1` is missing.

## rubygems_deploy

Use `rubygems_deploy` to build a gem from its sources and push it to
rubygems.org.

```starlark
load("@rules_dx//deploy:defs.bzl", "rubygems_deploy")

rubygems_deploy(
    name = "rubygems_demo",
    gem = ":rubygems_demo_gem",
)
```

- `gem`: required. The gemspec and the files it packs, such as a
  `ruby_library`. The gemspec must be `<gem name>.gemspec`.
- `package`: the gem name. Defaults to `name`.
- `version`: empty by default, which publishes `spec.version` from the
  gemspec. When you set it, it must equal `spec.version`.
- `ruby`: optional. The `ruby` executable whose `gem` builds and pushes.
  Defaults to the Ruby that rules_dx pins, `@ruby//:ruby_file`.
- `ruby_files`: the files that `ruby` needs. Defaults to `@ruby//:files`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:rubygems_demo
```

The dry run stages the sources and runs `gem build`. It checks that the
gemspec name and version match the target, and that the gem packs exactly the
sources, not counting the gemspec. It writes `<name>-<version>.gem` to the
output directory.

Before you publish, you need:

- A rubygems.org API key for `RUBYGEMS_API_TOKEN`.

Publish:

```sh
RUBYGEMS_PUBLISH_APPROVED=1 RUBYGEMS_API_TOKEN=... \
dx deploy --apply //pkg:rubygems_demo
```

The token reaches `gem push` as `GEM_HOST_API_KEY`. If the version is
already pushed, rubygems.org refuses it. The run prints the last `gem`
output lines and exits 1.

A live run refuses, with exit code 1, when:

- The gemspec version is `0.0.0` or `0.0.0-dryrun`.
- `RUBYGEMS_API_TOKEN` is missing.
- `RUBYGEMS_PUBLISH_APPROVED=1` is missing.

## github_deploy

Use `github_deploy` to stage pinned files for a draft GitHub Release and
create the draft.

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

- `artifacts`: required. Targets that build the files to attach. Put a file
  from your source tree in a `filegroup`. Asset names must be unique.
  An empty list creates a draft with release notes only.
- `release_tag`: the tag. Defaults to `v0.0.0-dryrun`.
- `tag_from_head`: `True` uses the tag that points at HEAD. Defaults to
  `False`. You cannot set both `release_tag` and `tag_from_head`.
- `notes`: `commits` or `none`. Defaults to `commits`.
- `notes_file`: a markdown file used as the release body. It needs
  `notes = "none"`.
- `notes_diff`: workspace paths, such as `["api/"]`. With
  `notes = "commits"` the body ends with their `git diff` since the previous
  tag, or their full content on the first release.
- `sign`: `auto`, `off` or `required`. Defaults to `auto`. A live run signs
  each asset with the pinned cosign and uploads `<asset>.sigstore.json` when
  `COSIGN_KEY` is set or the run has a GitHub OIDC token
  (`ACTIONS_ID_TOKEN_REQUEST_URL`). `required` fails without either. For an
  encrypted `COSIGN_KEY`, also set `COSIGN_PASSWORD`.
- `registry_deploys`: `crates_deploy` and `maven_deploy` targets published
  in the same release. The release body gets an `## Attestations` section
  with one `gh attestation verify <file> -R <owner>/<repo> --signer-workflow
devhusdk/rules_dx/.github/workflows/reusable-release.yml` line for each
  `.crate` and each `maven_deploy` file.
- `attach`: `True` also uploads the `maven_deploy` files as release assets,
  and the `<name>-<version>.crate` of each `crates_deploy`. A live run
  downloads that `.crate` from crates.io, checks its sha256 against the
  sparse index `cksum`, and checks that it holds only the pinned sources
  (`Cargo.toml.orig` equal to the pinned `Cargo.toml`). Run the
  `crates_deploy` before the `github_deploy`; `reusable-release.yml` does.
  Defaults to `True`.
- `sbom`: options for the [package list](#sbom), which is also uploaded as a
  release asset.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).
- `go_modules`: the workspace-relative module directories that `api_compat`
  checks. Empty means the `go.mod` at the root.

Check it first. This publishes nothing:

```sh
dx deploy //pkg:github_demo
```

The dry run stages `<name>-release/` with the assets, none for a notes-only
draft, and a `would-run.txt` that holds their sha256 and the
`gh release create` command. Its `sign:` line names the identity it would
sign with, or `none`, and it lists each `<asset>.sigstore.json` it would
upload.

It also prints each asset's size in the latest published release, read with
`gh release view`, so you can set a budget from it. Without a network or a
login, it prints why that release is unavailable and still succeeds.

Before you publish, you need:

- A GitHub login: `GH_TOKEN` or `GITHUB_TOKEN` in your shell, or an earlier
  `gh auth login`.
- The tag already pushed to GitHub.
- `GITHUB_REPOSITORY` set to `<owner>/<repo>` when `registry_deploys` is
  set.

Publish:

```sh
GITHUB_PUBLISH_APPROVED=1 dx deploy --apply //pkg:github_demo
```

This runs `gh release create <tag> <assets> --draft --verify-tag`.

A live run refuses, with exit code 1, when:

- The tag is `v0.0.0-dryrun` or `v0.0.0`.
- `GITHUB_PUBLISH_APPROVED=1` is missing.
- `registry_deploys` is set and `GITHUB_REPOSITORY` is missing.
- `sign = "required"` and there is neither `COSIGN_KEY` nor an OIDC token.

## homebrew_tap_deploy

Use `homebrew_tap_deploy` to render a Homebrew formula from a
`github_deploy` release and push it to a tap repository.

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

- `release`: required. The `github_deploy` target. Its tag gives the
  version. Its `.tar.gz`, `.tgz` and `.zip` assets become the formula urls.
- `repo`: required. The GitHub `owner/repository` that hosts the release.
- `tap`: required. The GitHub `owner/repository` of the tap.
- `formula`: the formula name. Defaults to `name`.
- `binary`: the file at the top of each archive, installed into `bin`.
  Defaults to `formula`.
- `desc`: the formula description. Defaults to the formula name.
- `homepage`: the formula homepage. Defaults to `https://github.com/<repo>`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Each asset name must name its platform:

- The OS: `darwin`, `macos` or `apple`, or `linux`.
- The CPU: `arm64` or `aarch64`, or `x86_64`, `amd64` or `x64`.

Other assets are ignored. The sha256 comes from the asset file. When the
release has a sibling `<asset>.sha256`, the two must match.

Check it first. This pushes nothing:

```sh
dx deploy //pkg:tool_tap
```

The dry run writes `<name>-tap/Formula/<formula>.rb` and `would-run.txt`
into the output tree. It then runs `ruby -c` on the formula, and exits 1 when
the formula does not parse.

Before you publish, you need:

- A token with write access to the tap for `HOMEBREW_TAP_API_TOKEN`.

Publish:

```sh
HOMEBREW_TAP_PUBLISH_APPROVED=1 HOMEBREW_TAP_API_TOKEN=... \
dx deploy --apply //pkg:tool_tap
```

This commits `Formula/<formula>.rb` to the tap's default branch through the
contents API.

A live run refuses, with exit code 1, when:

- The release tag is a placeholder, such as `v0.0.0-dryrun`.
- `HOMEBREW_TAP_API_TOKEN` is missing.
- `HOMEBREW_TAP_PUBLISH_APPROVED=1` is missing.

## linux_package_deploy

Use `linux_package_deploy` to build `.deb`, `.rpm` and `.apk` packages from
one binary with a pinned `nfpm`, and attach them to a draft GitHub Release
through `github_deploy`.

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

- `binary`: required. The executable to install. The build fails when it, or
  a program in `extra_files`,
  [needs other files](#programs-that-need-other-files) that `extra_files`
  does not list.
- `version`: required. The package version, such as `1.2.3`. It must start
  with a digit.
- `install_path`: where `binary` is installed. Defaults to
  `/usr/bin/<package>`.
- `formats`: any of `deb`, `rpm` and `apk`. Defaults to `["deb", "rpm"]`.
- `platforms`: `["linux_x86_64"]` or `["linux_arm64"]`. The binary and
  `extra_files` build for it, and it sets the package architecture, `amd64`
  or `arm64`. Defaults to the platform you build for. Other operating systems
  fail.
- `package`: the package name. Defaults to `name`. When you set it, `name`
  need not be a valid package name.
- `maintainer`: `Name <email>`. Defaults to
  `unknown <unknown@example.com>`.
- `description`: defaults to the package name.
- `extra_files`: more files, mapped to absolute install paths. They are
  installed as `0644`. A program that a rule such as `rust_binary` or
  `sh_binary` builds is installed as `0755`.
- `runtime`: [`native_runtime`](#shared-libraries) targets for the shared
  libraries that `binary` and `extra_files` need. A library is installed in
  the folder of `install_path` and its notice as
  `/usr/share/doc/<package>/notices/<name>`. To install a library elsewhere,
  list it in `extra_files` instead. Defaults to `[]`.
- `release_tag`, `tag_from_head`, `notes`, `notes_file`, `build_mode`,
  `sbom`: as for [`github_deploy`](#github_deploy).

`nfpm` runs on Linux x86_64, Linux arm64, macOS arm64, Windows x86_64 and
Windows arm64 hosts.

Build the files only:

```sh
bazel build //pkg:demo_deb
```

This writes `demo_<version>_<arch>.deb`. Each format has its own
`<name>_<format>` target.

Check it first. This publishes nothing:

```sh
dx deploy //pkg:demo
```

The dry run stages the packages as `github_deploy` does.

Before you publish, you need what [`github_deploy`](#github_deploy) needs.

Publish:

```sh
GITHUB_PUBLISH_APPROVED=1 dx deploy --apply //pkg:demo
```

This attaches the packages to the draft release. A live run refuses what a
`github_deploy` live run refuses.

## pub_deploy

Use `pub_deploy` to stage a Dart or Flutter package and publish it to
pub.dev.

```starlark
load("@rules_dx//deploy:defs.bzl", "pub_deploy")

pub_deploy(
    name = "pub_demo",
    srcs = [":pub_demo_package"],
)
```

- `srcs`: required. The package files, including `pubspec.yaml` and
  `CHANGELOG.md`.
- `package`: the package name, in lowercase letters, digits and `_`.
  Defaults to `name`.
- `version`: empty by default, which publishes the version in
  `pubspec.yaml`. When you set it, it must equal that version. Either way,
  `CHANGELOG.md` needs a heading for it.
- `registry_url`: an https URL. Defaults to `https://pub.dev`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).
  Flutter packages skip the check on hosts without the pinned Flutter SDK.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:pub_demo
```

The dry run checks `pubspec.yaml` and `CHANGELOG.md` and stages
`<name>-package/`. It runs `dart pub publish --dry-run` on a copy when `dart`
is on `PATH`, and prints a skip line when it is not. A package with a
top-level `flutter:` section uses `flutter` instead of `dart`.

Before you publish, you need:

- `dart` on `PATH`, or `flutter` for a Flutter package.
- A pub.dev token for `PUB_API_TOKEN`.

Publish:

```sh
PUB_PUBLISH_APPROVED=1 PUB_API_TOKEN=... \
dx deploy --apply //pkg:pub_demo
```

This repeats the dry run, then runs `pub publish --force`. The token reaches
`dart pub token add --env-var`. It lands only in a temporary `PUB_CACHE`,
which is removed afterwards.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `PUB_API_TOKEN` is missing.
- `PUB_PUBLISH_APPROVED=1` is missing.
- `dart`, or `flutter` for a Flutter package, is not on `PATH`.

## nuget_deploy

Use `nuget_deploy` to stage one nupkg as a local folder feed and push it to a
NuGet source.

```starlark
load("@rules_dx//deploy:defs.bzl", "nuget_deploy")

nuget_deploy(
    name = "nuget_demo",
    nupkg = ":nuget_demo_nupkg",
)
```

- `nupkg`: required. One `.nupkg` file.
- `package`: the package id. Defaults to `name`. It must match the nuspec id.
- `version`: optional. It must match the nuspec version.
- `registry_url`: an https URL. Defaults to
  `https://api.nuget.org/v3/index.json`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:nuget_demo
```

The dry run checks the nuspec id and version against `package` and
`version`, and stages `<name>-feed/` with the nupkg.

Before you publish, you need:

- A NuGet API key for `NUGET_API_TOKEN`.

Publish:

```sh
NUGET_PUBLISH_APPROVED=1 NUGET_API_TOKEN=... \
dx deploy --apply //pkg:nuget_demo
```

This runs `dotnet nuget push --skip-duplicate`. The key reaches `dotnet`
through the environment, never the command line. If the version is already
on the source, the push is skipped. The run prints
`nuget_deploy: skipped <id> <version>: already on <source>` and exits 0.

A live run refuses, with exit code 1, when:

- The nuspec version is `0.0.0` or `0.0.0-dryrun`.
- `NUGET_API_TOKEN` is missing.
- `NUGET_PUBLISH_APPROVED=1` is missing.

## cpan_deploy

Use `cpan_deploy` to stage one distribution tarball and upload it to PAUSE,
the CPAN upload server.

```starlark
load("@rules_dx//deploy:defs.bzl", "cpan_deploy")

cpan_deploy(
    name = "cpan-demo",
    dist = ":cpan_demo_dist",
    package = "Cpan-Demo",
)
```

- `dist`: required. One `<Dist>-<version>.tar.gz` that holds
  `<Dist>-<version>/META.json` or `META.yml`.
- `package`: the distribution name. Defaults to `name`. It must match the
  file name.
- `version`: optional. It must match the version in the file name.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:cpan-demo
```

The dry run checks the name and version and stages `<name>-dist/` with the
tarball.

Before you publish, you need:

- Your PAUSE user name for `CPAN_API_USER`.
- Your PAUSE password for `CPAN_API_TOKEN`.

You do not need `perl`.

Publish:

```sh
CPAN_PUBLISH_APPROVED=1 CPAN_API_USER=... CPAN_API_TOKEN=... \
dx deploy --apply //pkg:cpan-demo
```

This posts the tarball to
`https://pause.perl.org/pause/authenquery?ACTION=add_uri` with HTTP basic
auth.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `CPAN_API_USER` or `CPAN_API_TOKEN` is missing.
- `CPAN_PUBLISH_APPROVED=1` is missing.

## conan_deploy

Use `conan_deploy` to stage one Conan recipe, then create it and upload it to
a Conan remote.

```starlark
load("@rules_dx//deploy:defs.bzl", "conan_deploy")

conan_deploy(
    name = "conan_demo",
    recipe = ":conan_demo_recipe",
    remote = "center2",
    remote_url = "https://center2.conan.io",
)
```

- `recipe`: required. The files, including `conanfile.py` and its sources.
- `remote`: required. The remote name, in lowercase letters, digits, `_`
  and `-`.
- `remote_url`: required. The https URL of the remote.
- `package`: the package name. Defaults to `name`. It must match `name` in
  `conanfile.py` when the recipe sets one.
- `version`: optional. It must match `version` in `conanfile.py`. You need it
  when the recipe sets none.
- `conan`, `conan_files`: optional. A `conan` executable and the files it
  needs. Defaults to the pinned conan on Linux x86_64 and arm64, macOS x86_64
  and arm64, and Windows x86_64 and arm64. On other hosts the target is skipped unless
  you set `conan`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:conan_demo
```

The dry run checks the recipe and stages `<name>-recipe/`.

Before you publish, you need:

- A remote user name for `CONAN_LOGIN_USERNAME`.
- Its password or token for `CONAN_PASSWORD`.

Publish:

```sh
CONAN_PUBLISH_APPROVED=1 CONAN_LOGIN_USERNAME=... CONAN_PASSWORD=... \
dx deploy --apply //pkg:conan_demo
```

This uses a private `CONAN_HOME` and runs `conan profile detect`,
`conan remote add`, `conan create` and `conan upload --confirm`. Only the
`conan upload` step gets the credentials, through its environment.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `CONAN_LOGIN_USERNAME` or `CONAN_PASSWORD` is missing.
- `CONAN_PUBLISH_APPROVED=1` is missing.

## hackage_deploy

Use `hackage_deploy` to stage one cabal sdist and upload it to Hackage.

```starlark
load("@rules_dx//deploy:defs.bzl", "hackage_deploy")

hackage_deploy(
    name = "hackage-demo",
    sdist = ":hackage_demo_sdist",
)
```

- `sdist`: required. One `<package>-<version>.tar.gz` made by `cabal sdist`.
- `package`: the package name. Defaults to `name`. It must match `name` in
  the `.cabal` file.
- `version`: optional. It must match `version` in the `.cabal` file.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:hackage-demo
```

Every run checks that the sdist holds `<package>-<version>/<package>.cabal`,
and that the file declares the name and version in the sdist file name. The
dry run then stages `<name>-sdist/` with the sdist.

Before you publish, you need:

- `cabal` on `PATH`.
- A Hackage API token for `HACKAGE_API_TOKEN`.

Publish:

```sh
HACKAGE_PUBLISH_APPROVED=1 HACKAGE_API_TOKEN=... \
dx deploy --apply //pkg:hackage-demo
```

This runs `cabal upload --publish <sdist>`. `CABAL_CONFIG` names a mode 0600
config in a private temp directory that holds the token, so the upload
ignores your own cabal config.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `HACKAGE_API_TOKEN` is missing, or holds whitespace or control characters.
- `HACKAGE_PUBLISH_APPROVED=1` is missing.
- `cabal` is not on `PATH`.

## luarocks_deploy

Use `luarocks_deploy` to stage one rockspec and upload it to LuaRocks.

```starlark
load("@rules_dx//deploy:defs.bzl", "luarocks_deploy")

luarocks_deploy(
    name = "luarocks_demo",
    rockspec = ":luarocks_demo_rockspec",
)
```

- `rockspec`: required. One `<package>-<version>.rockspec`.
- `package`: the rock name. Defaults to `name`. It must match `package` in
  the rockspec.
- `version`: optional. It must match `version` in the rockspec, with or
  without the `-<revision>` suffix.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:luarocks_demo
```

Every run checks that the rockspec file name is
`<package>-<version>.rockspec` for the package and version it declares. The
dry run then stages `<name>-rock/` with the rockspec. It does not run
`luarocks`.

Before you publish, you need:

- `luarocks` on `PATH`.
- A LuaRocks API key for `LUAROCKS_API_TOKEN`.

Publish:

```sh
LUAROCKS_PUBLISH_APPROVED=1 LUAROCKS_API_TOKEN=... \
dx deploy --apply //pkg:luarocks_demo
```

This runs `luarocks upload <rockspec>`, which packs the source rock and
uploads it. `LUAROCKS_CONFIG` names an empty config in a private temp
directory, next to a mode 0600 `upload_config.lua` that holds the key. The
upload ignores your own LuaRocks config and saves nothing to it.

A live run refuses, with exit code 1, when:

- The version without its `-<revision>` suffix is `0.0.0` or `0.0.0-dryrun`.
- `LUAROCKS_API_TOKEN` is missing, or holds whitespace, control characters,
  `"` or `\`.
- `LUAROCKS_PUBLISH_APPROVED=1` is missing.
- `luarocks` is not on `PATH`.

## Base images

[`oci_image_from_binary`](#oci_image_from_binary) builds on these images, which
rules_dx pins by digest. Choose one with `base`:

| `base`   | Image                                 |
| -------- | ------------------------------------- |
| `static` | `gcr.io/distroless/static-debian13`   |
| `cc`     | `gcr.io/distroless/cc-debian13`       |
| `python` | `gcr.io/distroless/python3-debian13`  |
| `java`   | `gcr.io/distroless/java21-debian13`   |
| `node`   | `gcr.io/distroless/nodejs22-debian13` |
| `dotnet` | `mcr.microsoft.com/dotnet/runtime`    |

The first build fetches the layers. Later builds use the Bazel cache and need
no network.

For [`oci_image`](#oci_image), pull the base image in your own `MODULE.bazel`:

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

Use `oci_image_from_binary` to build a container image from one binary, with
no Dockerfile. It only builds files. Publish the image with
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

Build it:

```sh
bazel build //pkg:image
```

With one platform, `<name>` is an `oci_image`. With several, it is an
`oci_image_index` that builds the binary once per platform, and `oci_deploy`
takes one of its `platforms`. The macro also makes:

- `<name>_load`: loads the image into a local container runtime when you
  `dx run` it. With several platforms it loads the first one.
- `<name>_binary`: the binary built for Linux.
- `<image>.format`, `<image>.lint` and `<image>.typecheck`: the checks of each
  image. `<image>` is `<name>` with one platform, and `<name>_image_<arch>`,
  such as `<name>_image_amd64`, with several. `dx lint //pkg:image` runs them
  for every platform.
- `<image>_quality`: the private target that holds the image config for those
  checks.

These names are reserved. If your `BUILD` file already has a target with one of
them, Bazel stops with an error that the name is already used. Rename your
target, or turn that check off with the tag `no-format`, `no-lint` or
`no-typecheck`.

The build fails when the image has no ELF interpreter or shared library that
the program it starts needs, and names the missing file:

```text
//pkg:image: /app/hello cannot start in the image
  base static: the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello is not in the image
Pick a base that has these files, or link the binary statically.
```

The build also fails when that program is built for another architecture than
the image. Libraries the program opens by name while it runs are not checked.

To leave glibc out of the image of a `rust_binary`, name the musl platforms.
The binary links statically, and the image uses the `static` base:

```starlark
load("@rules_dx//deploy:defs.bzl", "oci_image_from_binary")
load("@rules_dx//rust:defs.bzl", "rust_binary")

rust_binary(
    name = "hello",
    srcs = ["hello.rs"],
)

oci_image_from_binary(
    name = "image",
    binary = ":hello",
    platforms = [
        "linux_arm64_musl",
        "linux_x86_64_musl",
    ],
)
```

The binary and its runfiles go in one layer under `/app`. The layer holds the
binary once, and its paths in the runfiles are links to it. The entrypoint is
`/app/<binary name>`. With a `python`, `node` or `dotnet` base, that layer
leaves out the managed interpreter or runtime from the binary's runfiles: the
image runs the base's own, or the `runtime` layer's.

- `binary`: required. A `rust_binary`, `go_binary`, `cc_binary` or zig
  binary, or the app a `python`, `java`, `node` or `dotnet` base runs.
- `base`: the base image. `static` or `cc`, the distroless images in
  [Base images](#base-images), or `python`, `java`, `node` or `dotnet`.
  `dotnet` has no ASP.NET Core, so an app that needs it also needs
  `runtime = True`. The build fails when the image has no .NET framework that
  the app needs.
  Without `base`, the image uses `static` when the binary can start there and
  `cc` when the binary needs glibc.
- `main`: the workspace path of the file that a `python`, `node` or `dotnet`
  base runs, such as `app/server.py`. Defaults to the main script of the
  `python_binary` or `javascript_binary`, the compiled main of the
  `typescript_binary`, or the assembly that a .NET binary builds. Set it to run
  another file in the binary's runfiles. The build fails when the file is not
  there, or when the binary does not name its main file.
- `main_class`: the class of a `java` base. Defaults to the `main_class` of
  the `java_binary`, written to an argument file next to the jars.
- `runtime`: `True` or `False`, for the `python`, `java`, `node` and
  `dotnet` bases. Defaults to `False`. `True` replaces the base interpreter
  with a layer from the managed toolchain, installed under `/opt/<base>` on
  the distroless `cc` image. The dotnet runtime includes ASP.NET Core and runs
  with invariant globalization.
- `platforms`: `linux_x86_64` or `linux_x86_64_musl`, `linux_arm64` or
  `linux_arm64_musl`, or one of each architecture for an image index.
  Defaults to `["linux_x86_64"]`.
- `structure_tests`: container-structure-test config files, `.yaml`, `.yml`
  or `.json`, that `dx typecheck` runs against the image. Defaults to `[]`.
- `tags`, `visibility`, `testonly`: passed on to the image targets.

The image targets are incompatible with a Windows target platform, so a
wildcard build on Windows skips them. A Windows exec platform still builds
the Linux binary of an image, the `<name>_binary` target, with the
Linux-target Rust and cc toolchains.

## oci_image

Use `oci_image` when you choose the layers of a container image yourself. It is
the `oci_image` of the `rules_oci` module, and also checks the image config.
[Base images](#base-images) shows how to declare `@static_base`. `pkg_tar` makes
a layer from the files you list. It comes from the `rules_pkg` module, so add
`bazel_dep(name = "rules_pkg", version = "1.4.0")` to `MODULE.bazel`.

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

Check it:

```sh
dx lint //pkg:image
dx typecheck //pkg:image
```

The macro makes `<name>.format`, `<name>.lint` and `<name>.typecheck`. Turn one
off with the tag `no-format`, `no-lint` or `no-typecheck`. An `oci_image` that
you load from `rules_oci` builds the same image and gets no checks.

- `structure_tests`: container-structure-test config files, `.yaml`, `.yml` or
  `.json`, that `<name>.typecheck` runs against the image. Defaults to `[]`.
- Every other attribute goes to the `oci_image` of `rules_oci`.

## oci_deploy

Use `oci_deploy` to stage one image as a local OCI layout and push it to a
container registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "oci_deploy")

oci_deploy(
    name = "oci_demo",
    image_tar = ":oci_demo_tar",
    platforms = ["linux_x86_64"],
)
```

- `image_tar`: required. One image: a `docker save` or OCI layout archive,
  `.tar` or `.tar.gz`, or an OCI layout directory such as a rules_oci
  `oci_image`.
- `platforms`: required. The one platform the image is for,
  `["linux_x86_64"]` or `["linux_arm64"]`. It picks the image to push from an
  image index, and does not rebuild `image_tar`.
- `image_tag`: defaults to `latest`. At most 128 characters, and it must
  not start with `.` or `-`.
- `registry`: defaults to `ghcr.io`. It may carry a path prefix, such as
  `ghcr.io/example`. The host is case-insensitive. The path after it must be
  lowercase with no empty segments.
- `repository`: lowercase OCI path segments. Defaults to `name`, so a
  mixed-case target name needs `repository` set.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `size_budget`: optional, such as `500MB`. The build fails when the image,
  the archive file or the layout directory tree, is larger.
- `sbom`: optional. Options for the [package list](#sbom), which is attested to
  the pushed digest.
- `scan`: `off`, `warn` or `fail`. Defaults to `fail`. Scans the staged
  image for vulnerabilities with `trivy`. See below.
- `scan_severity`: the lowest severity the scan reports: `LOW`, `MEDIUM`,
  `HIGH` or `CRITICAL`. Defaults to `HIGH`. It is an error with
  `scan = "off"`.
- `sign`: `auto`, `off` or `required`. Defaults to `auto`. See below.

The scan runs `trivy`, from `DX_TRIVY_BIN` or else `PATH`, offline against a
pinned database. Findings that an exception in the workspace `security.toml`
covers are left out. With `warn`, the run prints the findings. With `fail`,
findings or a scan error make the run exit 1.

With `sign` set to `auto` or `required`, a live run signs the pushed image
with the pinned cosign when `COSIGN_KEY` is set or the run has a GitHub OIDC
token (`ACTIONS_ID_TOKEN_REQUEST_URL`). After the push it runs
`cosign sign --yes <registry>/<repository>@<digest>` and, unless the target has
the tag `no-sbom`,
`cosign attest --yes --type spdxjson --predicate <sbom> <ref>`. A keyless run
then checks both with `cosign verify` and `cosign verify-attestation`. Set
`COSIGN_REPOSITORY` to store the signatures in another repository, and
`COSIGN_PASSWORD` when `COSIGN_KEY` is encrypted.

Check it first. This needs no credentials and pushes nothing. It needs `trivy`
on `PATH`, unless `scan` is `off`:

```sh
dx deploy //pkg:oci_demo
```

The dry run stages `<repository>-oci-layout/` with an `index.json` and
prints the image size in bytes. It prints the signing identity, or `none`,
and the cosign commands a live run would run. Then it runs the scan.

Before you publish, you need:

- A registry user name for `OCI_API_USER`.
- A registry token or password for `OCI_API_TOKEN`.

You do not need `docker`.

Publish:

```sh
OCI_PUBLISH_APPROVED=1 OCI_API_USER=... OCI_API_TOKEN=... \
dx deploy --apply //pkg:oci_demo
```

This stages the same layout into the output directory, scans it and uploads
it over HTTPS with the OCI Distribution API. It sends the credentials as a
Basic login, or trades them for a bearer token, as the registry asks. Layers
go up as staged, so uncompressed layers stay uncompressed. It prints
`oci_deploy: pushed <registry>/<repository>:<tag>@sha256:...`, the digest of
the staged manifest.

`docker.io` pushes to `registry-1.docker.io`, and a single-segment
repository gets `library/`. Plain-HTTP registries are not supported.

A live run refuses, with exit code 1, when:

- The tag is `0.0.0` or `0.0.0-dryrun`.
- `OCI_API_USER` or `OCI_API_TOKEN` is missing.
- `OCI_PUBLISH_APPROVED=1` is missing.
- `scan = "fail"` and the scan finds something or cannot run.
- `sign = "required"` and there is neither `COSIGN_KEY` nor an OIDC token.

## octopus_deploy

Use `octopus_deploy` to stage one package for Octopus Deploy, push it to an
Octopus server and create a release.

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

- `srcs`: required. One `.tar.gz` named `<package>.<version>.tar.gz`.
- `project`: required. The Octopus project.
- `registry_url`: required. The server, an https URL. `OCTOPUS_URL` overrides
  it.
- `package`: the Octopus package id. Defaults to `name`.
- `channel`: defaults to `Default`.
- `version`: empty by default, which takes the version from the archive file
  name. When you set it, it must match that version.
- `deploy_to`: the environments to deploy the release to. Defaults to `[]`.
- `space`: empty by default, which means the default space. `OCTOPUS_SPACE`
  overrides it.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:octopus_demo
```

The dry run checks the package and the spec, and stages `<name>-drop/` with
the package and a `would-run.txt`. That file lists the space and the Octopus
API requests a live run sends, with `{spaceId}` in place of the space id. It
sends nothing.

Before you publish, you need:

- An Octopus API key for `OCTOPUS_API_TOKEN`.

Publish:

```sh
OCTOPUS_PUBLISH_APPROVED=1 OCTOPUS_API_TOKEN=... \
dx deploy --apply //pkg:octopus_demo
```

`dx` calls the Octopus REST API over https and checks the server certificate.
It sends, in order:

1. `GET /api/spaces/all` to find the space id. An empty `space` picks the
   server's default space. Otherwise the space matches by name, ignoring case,
   then by id.
2. `POST /api/<spaceId>/packages/raw?overwriteMode=FailIfExists` with the
   package.
3. `POST /api/<spaceId>/releases/create/v1` for `project`, `channel` and the
   version.
4. `POST /api/<spaceId>/deployments/create/untenanted/v1` with every
   `deploy_to` entry. Skipped when `deploy_to` is empty.

Deployments are queued, not awaited. The key goes only in the
`X-Octopus-ApiKey` header. Redirects are not followed. Errors show the server's
`ErrorMessage` with the key replaced by `[redacted]`.

If the version is already on the server, the upload fails, the run exits 1 and
the hint names `FailIfExists`. That includes a rerun after a failed release or
deployment step.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- The server URL is not https, or holds a user or password.
- `OCTOPUS_API_TOKEN` is missing.
- `OCTOPUS_PUBLISH_APPROVED=1` is missing.

A live run fails, with exit code 1, when:

- The server rejects the key (HTTP 401 or 403).
- No space matches `space`, or the server has no default space.
- Any request fails or returns a status outside 2xx.

## pypi_deploy

Use `pypi_deploy` to stage one wheel and an optional sdist as a local PEP 503
index, and upload them to PyPI with `twine`.

```starlark
load("@rules_dx//deploy:defs.bzl", "pypi_deploy")

pypi_deploy(
    name = "pypi_demo",
    sdist = ":pypi_demo_sdist",
    wheel = ":pypi_demo_wheel",
)
```

- `name`: the distribution name. Letters, digits, `.`, `_` and `-` only, and
  it must start and end with a letter or digit. It names the wheelhouse
  directory.
- `wheel`: required. One `.whl` file named
  `name-version-python-abi-platform.whl`. An optional build tag adds a sixth
  field. To build one, add `bazel_dep(name = "rules_python", version = "...")`
  to `MODULE.bazel` and load `py_wheel` from
  `@rules_python//python:packaging.bzl`. `pypi_deploy` never rebuilds an
  extension from the sdist.
- `sdist`: optional. One `.tar.gz` file named `name-version.tar.gz`. Its
  project and version must match the wheel's.
- `registry_url`: an https URL. Defaults to
  `https://upload.pypi.org/legacy/`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.
- `api_compat`, `api_baseline`: see [Public API compatibility](#public-api-compatibility).
- `api_package`: the import name the API check reads. Defaults to the
  distribution name.
- `api_src`: the workspace-relative source directory the API check reads at
  the git tag. `api_baseline = "git"` needs it. `api_src` and `api_package`
  are an error with `api_compat = "off"`.

Project names are PEP 503 normalized: lowercased, with each run of `.`, `_`
or `-` replaced by one `-`.

Check it first. This needs no credentials and uploads nothing:

```sh
dx deploy //pkg:pypi_demo
```

The dry run checks the wheel and sdist file names and that their project and
version match. It does not run `twine`. It writes this tree into the output
directory, see [Common behavior](#common-behavior):

```text
<name>-wheelhouse/
  <wheel file>
  <sdist file>          only when sdist is set
  simple-index/
    <project>/
      index.html
```

`index.html` has one link per file, sorted by file name. Each link points to
`../../<file>#sha256=<digest>`. The run prints:

```text
pypi_deploy: staged <name> (build_mode: <build_mode>)
  auth: <PYPI_API_TOKEN | trusted publishing | none>
  wheelhouse: <path>/<name>-wheelhouse
  index: <path>/<name>-wheelhouse/simple-index/<project>/index.html
```

Before you publish, you need:

- `twine` on `PATH`.
- A PyPI API token for `PYPI_API_TOKEN`, or a GitHub trusted-publisher
  identity: `ACTIONS_ID_TOKEN_REQUEST_URL` and
  `ACTIONS_ID_TOKEN_REQUEST_TOKEN`.

Publish:

```sh
PYPI_PUBLISH_APPROVED=1 PYPI_API_TOKEN=... \
dx deploy --apply //pkg:pypi_demo
```

`PYPI_API_TOKEN` reaches `twine` as the password, with user name
`__token__`, never on the command line. Without it, the run trades the
GitHub identity for an upload token at `https://pypi.org/_/oidc/mint-token`,
or `https://test.pypi.org/_/oidc/mint-token` for `test.pypi.org`. Any other
registry needs `PYPI_API_TOKEN`.

Trusted publishing needs the upload step in a workflow file of the
publishing repository. A release through the rules_dx
`reusable-release.yml` sets `PYPI_API_TOKEN` and uploads without
attestations.

A trusted-publishing run first signs the staged files with
`pypi-attestations`, then passes the `.publish.attestation` files to
`twine upload --attestations`. Signing does not work on macOS x86_64 and
Windows arm64 hosts, so publish from there with `PYPI_API_TOKEN`. A
`PYPI_API_TOKEN` upload is not signed.

The live run does not write `<name>-wheelhouse/` and does not check file
names. It runs `twine check --strict`, then
`twine upload --non-interactive --repository-url <registry_url>` with the
wheel and sdist files. `twine` runs with a cleared environment. Only
`REQUESTS_CA_BUNDLE` and the keep-list in [Common behavior](#common-behavior)
pass through. On success it prints:

```text
pypi_deploy: uploaded <wheel file> to <registry_url>
```

If the version is already on PyPI, PyPI refuses the file. The run prints
`pypi_deploy: <file> version <version> is already on <url>; upload a new version`
and exits 1.

A live run refuses, with exit code 1, when:

- `PYPI_PUBLISH_APPROVED=1` is missing.
- The version is `0.0.0`.
- Neither `PYPI_API_TOKEN` nor a trusted-publisher identity is set.
- Trusted publishing runs from a reusable workflow of another repository:
  the `job_workflow_ref` claim names a repository other than the
  `repository` claim.
- Trusted publishing runs on a macOS x86_64 or Windows arm64 host.

Exit codes:

- `0`: the wheelhouse is staged, or the upload succeeds.
- `1`: invalid file names or a mismatched sdist, a refused live run, or a
  failed `twine` upload.

## helm_chart_deploy

Use `helm_chart_deploy` to package a `helm_library` with the pinned `helm`
and push it to an OCI registry.

```starlark
load("@rules_dx//deploy:defs.bzl", "helm_chart_deploy")

helm_chart_deploy(
    name = "helm_demo",
    chart = ":chart",
    registry = "ghcr.io/acme/charts",
)
```

- `chart`: required. A `helm_library` target with a `Chart.yaml`. Its files
  are copied to a staging directory.
- `registry`: required. A host plus an optional path, as for
  [`oci_deploy`](#oci_deploy): lowercase, with no empty segments.
- `repository`: a path below `registry`. Defaults to none.
- `version`: empty by default, which publishes the `version` in
  `Chart.yaml`. When you set it, it must equal that version.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

It always uses the pinned helm from `@rules_dx//config:tool_helm`, with a cleared
environment.

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:helm_demo
```

The dry run runs `helm lint`, then `helm package`, and prints the `.tgz`
path.

Before you publish, you need:

- A registry user name for `OCI_API_USER`.
- A registry token or password for `OCI_API_TOKEN`.

Publish:

```sh
HELM_PUBLISH_APPROVED=1 OCI_API_USER=... OCI_API_TOKEN=... \
dx deploy --apply //pkg:helm_demo
```

This logs in with `helm registry login` into a throwaway registry config,
runs `helm push <chart>.tgz oci://<registry>/<repository>`, and removes the
config.

A live run refuses, with exit code 1, when:

- The version is `0.0.0` or `0.0.0-dryrun`.
- `OCI_API_USER` or `OCI_API_TOKEN` is missing.
- `HELM_PUBLISH_APPROVED=1` is missing.

Exit codes:

- `0`: the chart is packaged, or pushed.
- `1`: a version mismatch, a lint or package failure, a refused live run, or
  a failed push.

## sbom

An SBOM (software bill of materials) lists the packages inside something you
ship. Every `*_deploy` macro that ships files, and every `*_binary` target you
write with a rules_dx macro, has one as `<name>.sbom`. You declare nothing:

```starlark
load("@rules_dx//deploy:defs.bzl", "github_deploy")

github_deploy(
    name = "app_release",
    artifacts = [":app"],
)
```

Build it:

```sh
bazel build //pkg:app_release.sbom
```

This writes `app_release.spdx.json`, an SPDX JSON file. `dx deploy` builds it
and stages it with the deployment. `github_deploy` uploads it, and `oci_deploy`
attests it to the image. A build of `//...` skips it.

It lists the third-party packages that your files depend on, with their
version, license and package URL. It reads them from the build targets, so you
do not name lock files. A package with no information is listed by the name of
its repository, with the license `NOASSERTION`. Many C and C++ packages carry
no information, so their entries have only that name.

To set a missing license, or correct one, add an entry to `license.toml` at
your workspace root. `dx license` reads the same entries. The license in the
entry replaces the one the package states:

```toml
[[inventory]]
package = "left-pad"
family = "npm"
versions = "1.3.0"
license = "WTFPL"
```

```starlark
github_deploy(
    name = "app_release",
    artifacts = [":app"],
    sbom = {
        "package_name": "app",
        "supplier": "Example Org",
    },
)
```

- `package_name`: the name of the described package and of the file. Defaults
  to the target's name.
- `supplier`: who ships the package. Defaults to `NOASSERTION`, the SPDX word
  for "not stated".

Turn it off with the tag `no-sbom`. `homebrew_tap_deploy` has none, because the
GitHub release it points at carries it.

A `deployment` that you write yourself takes a label instead, such as
`sbom = ":app.sbom"`.

## resources

Use `resources` to choose the path of each file in the `resources/` directory
of a [`consumer_archive`](#consumer_archive).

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

- `mappings`: required. Each source label and the relative path its file
  gets. A label gives exactly one file, and two labels cannot share a path.
- `processor`: optional. A program that writes each file instead of copying
  it. It gets `processor_args`, the source path and the output path.
- `processor_args`: extra arguments for `processor`.

## opam_deploy

Use `opam_deploy` to open a pull request to `ocaml/opam-repository` that adds
one package version.

```starlark
load("@rules_dx//deploy:defs.bzl", "opam_deploy")

opam_deploy(
    name = "opam_demo",
    opam_file = "opam",
    package = "demo",
    version = "1.2.0",
)
```

- `version`: required. Letters, digits, `.`, `_`, `+`, `~` and `-`.
- `opam_file`: required. A file named `opam`. A `name:` or `version:` field
  in it must equal `package` and `version`.
- `package`: the package name. Defaults to `name`. Letters, digits, `_`, `+`
  and `-`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and contacts nothing:

```sh
dx deploy //pkg:opam_demo
```

The dry run lints the file with opam and prints the target path
`packages/<package>/<package>.<version>/opam`.

Before you publish, you need:

- A GitHub token that can fork and open pull requests, for
  `OPAM_API_TOKEN`.

Publish:

```sh
OPAM_PUBLISH_APPROVED=1 OPAM_API_TOKEN=... \
dx deploy --apply //pkg:opam_demo
```

This forks `ocaml/opam-repository` and commits the file on a branch named
`<package>.<version>`. Characters outside `[A-Za-z0-9._-]`, such as `~`,
become `-` in the branch name. Then it opens the pull request against
`master`. A rerun updates the file on that branch and reports the pull
request that is already open.

A live run refuses, with exit code 1, when:

- `OPAM_API_TOKEN` is missing.
- `OPAM_PUBLISH_APPROVED=1` is missing.
- The version is `0.0.0` or `0.0.0-dryrun`.

## packagist_deploy

Use `packagist_deploy` to ask Packagist to update a package after you push
its git tag.

```starlark
load("@rules_dx//deploy:defs.bzl", "packagist_deploy")

packagist_deploy(
    name = "packagist_demo",
    composer_json = "composer.json",
    package = "acme/demo",
    repository_url = "https://github.com/acme/demo",
)
```

- `package`: required. `vendor/name`, lowercase. It must equal `name` in
  `composer_json`.
- `composer_json`: required. A file named `composer.json`.
- `repository_url`: required. The `https://` URL registered on Packagist.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and contacts nothing:

```sh
dx deploy //pkg:packagist_demo
```

The dry run checks the name and prints the request.

Before you publish, you need:

- The release tag pushed to the repository.
- Your Packagist user name for `PACKAGIST_USERNAME`.
- A Packagist API token for `PACKAGIST_API_TOKEN`.

Publish:

```sh
PACKAGIST_PUBLISH_APPROVED=1 PACKAGIST_USERNAME=... PACKAGIST_API_TOKEN=... \
dx deploy --apply //pkg:packagist_demo
```

This posts to `https://packagist.org/api/update-package`.

A live run refuses, with exit code 1, when:

- `PACKAGIST_USERNAME` or `PACKAGIST_API_TOKEN` is missing.
- `PACKAGIST_PUBLISH_APPROVED=1` is missing.

## powershell_gallery_deploy

Use `powershell_gallery_deploy` to pack a PowerShell module and publish it to
the PowerShell Gallery.

```starlark
load("@rules_dx//deploy:defs.bzl", "powershell_gallery_deploy")

powershell_gallery_deploy(
    name = "tasks_deploy",
    module = ":tasks_module",
    package = "Tasks",
)
```

- `module`: required. The files of the module, such as a `filegroup` with the
  `.psd1` manifest and the `.psm1` sources.
- `package`: the module name. Defaults to `name`. `<package>.psd1` must be in
  `module`.
- `version`: empty by default, which publishes `ModuleVersion` from the
  manifest. When you set it, it must equal the version of the package that
  `pwsh` packs.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:tasks_deploy
```

The dry run runs `Publish-PSResource` against a temporary folder. It writes
`<name>.<version>.nupkg` to the output directory.

Before you publish, you need:

- A PowerShell Gallery API key for `PSGALLERY_API_KEY`.

Publish:

```sh
PSGALLERY_PUBLISH_APPROVED=1 PSGALLERY_API_KEY=... \
dx deploy --apply //pkg:tasks_deploy
```

This packs the module, then runs `Publish-PSResource -Repository PSGallery`.
The key reaches `pwsh` through the environment, never the command line. If the
version is already published, the gallery refuses it.

A live run refuses, with exit code 1, when:

- The module version is `0.0.0` or `0.0.0-dryrun`.
- `PSGALLERY_API_KEY` is missing.
- `PSGALLERY_PUBLISH_APPROVED=1` is missing.

## ansible_galaxy_deploy

Use `ansible_galaxy_deploy` to build an Ansible collection and publish it to
Ansible Galaxy.

```starlark
load("@rules_dx//deploy:defs.bzl", "ansible_galaxy_deploy")

ansible_galaxy_deploy(
    name = "tasks_deploy",
    collection = ":tasks_collection",
    package = "acme.tasks",
)
```

- `collection`: required. The files of the collection, such as a `filegroup`
  with `galaxy.yml` and the sources.
- `package`: the collection name, as `namespace.name`. Defaults to `name`. Each
  part takes `a-z`, `0-9` and `_`.
- `version`: empty by default, which publishes `version` from `galaxy.yml`.
  When you set it, it must equal that version.
- `server_url`: an https URL. Defaults to `https://galaxy.ansible.com/`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

The rule runs the `ansible-galaxy` that rules_dx pins. It does not work on
macOS x86_64.

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:tasks_deploy
```

The dry run runs `ansible-galaxy collection build`. It writes
`<namespace>-<name>-<version>.tar.gz` to the output directory.

Before you publish, you need:

- A Galaxy API token for `ANSIBLE_GALAXY_TOKEN`.

Publish:

```sh
ANSIBLE_GALAXY_PUBLISH_APPROVED=1 ANSIBLE_GALAXY_TOKEN=... \
dx deploy --apply //pkg:tasks_deploy
```

This builds the collection, then runs `ansible-galaxy collection publish`. The
token reaches `ansible-galaxy` through the environment, never the command line.
If the version is already published, the server refuses it.

A live run refuses, with exit code 1, when:

- The collection version is `0.0.0` or `0.0.0-dryrun`.
- `ANSIBLE_GALAXY_TOKEN` is missing.
- `ANSIBLE_GALAXY_PUBLISH_APPROVED=1` is missing.

## bicep_registry_deploy

Use `bicep_registry_deploy` to publish a Bicep module to a registry, such as
Azure Container Registry.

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

- `module`: required. The `.bicep` file to publish.
- `registry`: required. The registry host, with no `https://` and no path.
- `version`: required. The tag to publish.
- `deps`: the `bicep_library` targets and files that `module` uses.
- `package`: the module path in the registry, in lowercase. Defaults to `name`.
- `build_mode`: `debug`, `dev` or `release`. Defaults to `release`.

The rule writes its own `bicepconfig.json`, so you cannot list one in `deps`.
It does not work on macOS x86_64.

Check it first. This needs no credentials and pushes nothing:

```sh
dx deploy //pkg:storage_deploy
```

The dry run runs `bicep build --no-restore`. It writes
`<last part of package>-<version>.json` to the output directory.

Before you publish, you need:

- A service principal that can push to the registry, for `AZURE_TENANT_ID`,
  `AZURE_CLIENT_ID` and `AZURE_CLIENT_SECRET`.

Publish:

```sh
BICEP_REGISTRY_PUBLISH_APPROVED=1 \
AZURE_TENANT_ID=... AZURE_CLIENT_ID=... AZURE_CLIENT_SECRET=... \
dx deploy --apply //pkg:storage_deploy
```

This runs `bicep publish` to `br:<registry>/<package>:<version>`. If the tag
is already published, bicep refuses it.

Bicep trusts `*.azurecr.io` and its other built-in registry hosts. For another
host, set `BICEP_TRUSTED_REGISTRIES` to its name, without a port.

A live run refuses, with exit code 1, when:

- `version` is `0.0.0` or `0.0.0-dryrun`.
- `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` or `AZURE_CLIENT_SECRET` is missing.
- `BICEP_REGISTRY_PUBLISH_APPROVED=1` is missing.

## Registries released by tag

Go, Julia, Swift and dub have no deploy rule. You release by pushing a git
tag. To add a GitHub release too, use `github_deploy` with `release_tag` set
to the tag.

- Go: push the tag `vX.Y.Z`. The module proxy fetches it from the
  repository.
- Julia: push the tag, then comment `@JuliaRegistrator register` on the
  commit.
- Swift: push a semver tag such as `1.2.0`. SwiftPM reads versions from tags.
- dub: push a semver tag such as `v1.2.0`. The dub registry reads versions
  from tags.

PHP, opam and CPAN have a deploy rule:

- PHP: run `composer validate`, push a tag, then run `packagist_deploy`.
- opam: run `opam_deploy`.
- CPAN: run `cpan_deploy`.

## Public API compatibility

`crates_deploy`, `maven_deploy`, `npm_deploy`, `pypi_deploy`, `nuget_deploy`,
`pub_deploy` and `github_deploy` check the public API the same way. Every run
compares the version you deploy with the highest earlier release and lists
the breaking changes.

- `api_compat`: `fail`, `warn` or `off`. Defaults to `fail`. With `fail`,
  breaking changes refuse the run unless the major version goes up. With
  `warn`, they are only printed.
- `api_baseline`: `registry` or `git`. Defaults to `registry`. `registry`
  reads the highest published version below the new one from the registry.
  `git` uses the highest `v*` tag below the new version. It is an error with
  `api_compat = "off"`.

A first release passes. When the earlier release cannot be fetched, the check
prints why and is skipped. The tools are pinned and come with the rule.

When the tool itself fails, for example because the code does not compile, the
run prints the tool's errors and says that nothing was compared. `fail`
refuses the run unless the major version goes up. `warn` lets it pass.

griffe reads Python source with Python 3.12. A public module that it cannot
parse, for example because of newer syntax, is not compared. If its source
changed, `fail` prints `could not check` with the module and line, and refuses
the run unless the major version goes up. Compare the module's public names by
hand, then deploy with `warn`. A private module counts only if a public name
comes from it.

| Rule                 | Tool                       | `registry` reads                            | `git` reads                                     |
| -------------------- | -------------------------- | ------------------------------------------- | ----------------------------------------------- |
| `crates_deploy`      | cargo-semver-checks        | crates.io                                   | the crate directory at the tag                  |
| `maven_deploy`       | japicmp                    | the jar from `maven-metadata.xml`           | the jar of the tag's version                    |
| `npm_deploy`         | api-extractor              | the npm packument and tarball               | the tarball of the tag's version                |
| `pypi_deploy`        | griffe                     | the PyPI JSON and its wheel                 | `api_src` at the tag                            |
| `nuget_deploy`       | Microsoft.DotNet.ApiCompat | the feed's package versions and `.nupkg`    | the `.nupkg` of the tag's version from the feed |
| `pub_deploy`         | dart_apitool               | the server's `api/packages/<name>` versions | the package directory at the tag                |
| `github_deploy` (Go) | apidiff                    | proxy.golang.org                            | `go_modules` at the tag                         |

## Common behavior

Except for `cloudflare_pages_deploy`, a dry run writes into the workspace
root, or into one directory you pass after `--`. A second argument is refused.
Files in the workspace root count as part of your change, and `dx lint` stops
when one is too large. Pass a directory outside the workspace, or delete the
files afterwards.

`git` and the tools a rule's section says it needs come from your `PATH`. Every
other tool comes with rules_dx, and is fetched only when a target you build
needs it.

A live run without its credentials or its `*_APPROVED=1` variable is refused.

Exit codes:

- `0`: staged or published.
- `1`: any failure or refusal.
- npm's or Wrangler's own code when `npm publish` or the Wrangler upload fails.

Publisher tools (`twine`, `dotnet`, `cargo`, `gh`, `npm`, `cabal`,
`luarocks`, `pwsh`, `ansible-galaxy`, `bicep`) run with a cleared environment
plus a keep-list for each tool.
`wrangler` has its own, narrower list. Secrets reach a tool only through that
environment, stdin or a temp file, never its command line. On Unix the temp
file is mode 0600. On Windows it relies on the access list of your temp
directory. In `npm`, `twine` and `dotnet` output, the token is
replaced with `[redacted]`, and the output appears when the tool exits. A failed `pwsh`,
`ansible-galaxy` or `bicep` step prints its last output lines, with the key,
token or client secret replaced by `[redacted]`.
