# Command Reference

This page shows you how to run any `dx` command: what to type, the flags every
command shares, what dx prints, and what its exit code means.

## Run a command

```sh
dx build //...
dx test //app/... -- --test_output=errors
dx lint //pkg/...
dx lint //... --output=json
```

Put the [global shim](#global-shim) on your PATH as `dx`. It runs the dx version
your `MODULE.bazel` names.

Put `dx` flags after the command name. Put Bazel flags after `--`. dx passes
everything after `--` to Bazel as it is.

A few Bazel words you will see on this page:

- A **target** is one thing Bazel can build, test or run, such as a library or a
  test. A `BUILD.bazel` file declares targets.
- A **package** is a directory with a `BUILD.bazel` file, plus the files under it
  that are not in another package.
- A **label** names one target: `//app:server` is the target `server` in the
  package `app`.
- A **pattern** names many targets. `//app/...` is every target under `app`.
  `//...` is every target in the workspace.

`dx <command> --help` prints the full flag list for one command.

## Commands

- [`dx build`](build-test-coverage.md): build targets.
- [`dx test`](build-test-coverage.md): run tests.
- [`dx coverage`](build-test-coverage.md): collect LCOV coverage.
- [`dx bench`](bench.md): run `dx-bench` tests and print their numbers.
- [`dx fetch`](fetch.md): download what targets need, for offline builds.
- [`dx run`](build-test-coverage.md): build and run a target.
- [`dx deploy`](deploy.md): dry run one deploy target, or publish it with `--apply`.
- [`dx lint`](quality.md): run linters.
- [`dx typecheck`](quality.md): run type checkers.
- [`dx format`](quality.md): check or rewrite formatting.
- [`dx check`](check.md): run generate, format, lint and typecheck in order.
- [`dx clean`](clean.md): reset the rebuildable state in `.dx/local`.
- [`dx lock`](lock.md): update `MODULE.bazel.lock`, or check that it is current.
- [`dx generate`](generate.md): update BUILD files with Gazelle.
- [`dx sync`](sync.md): select the tools and generated sources, and refresh the IDE files.
- [`dx security`](audit-update.md): run the security audit.
- [`dx license`](audit-update.md): run the license audit.
- [`dx update`](audit-update.md): update dependencies.
- [`dx docs`](docs.md): build and serve the docs site.
- [`dx fuzz`](fuzz.md): run fuzz targets for a time budget.
- [`dx init`](init.md): set up a workspace.
- [`dx status`](status.md): report workspace status.
- [`dx completion`](completion.md): print shell completions.
- [`dx upgrade`](upgrade.md): move the rules_dx version.
- [`dx watch`](watch.md): rebuild on changes.
- [`dx worktree`](worktree.md): lease warm checkout slots for agents.
- [`dx config`](config.md): list each tool's root config file, its base and whether you edited it.

Most commands that take `--apply` only check until you add it.
For airgapped hosts, see [Offline Bundle](offline-bundle.md).

## Scopes

A scope tells a command what to work on. It can be a label, a pattern, a file
or a directory. dx turns a file or directory into targets with a Bazel query, a
lookup of the targets that use it.

```sh
dx test //app:server_test
dx lint app/server.py
dx lint --here
dx test --affected
```

- No scope means `//...` for commands that take scopes.
- `--here` uses the directory tree you are in. It does not combine with
  explicit scopes.
- `--affected` uses the targets your changes reach: the changed targets and
  everything that depends on them. It compares the tree with the last run
  of the same command, adds the targets that run did not see pass, and runs everything when there is none. It does not combine
  with `--here`. With scopes, `build`, `test`, `coverage`, `fetch`, `lint`,
  `typecheck`, `format` and `check` keep only the affected targets inside them.
  Other commands reject scopes with it. Use it in CI pull request jobs, not
  locally.

Each command's defaults and the accepted shapes are in
[Scope Defaults](scope-defaults.md).

## Global Flags

Every command takes these.

| Flag | What it does |
| --- | --- |
| `-h`, `--help` | Print help. |
| `-V`, `--version` | Print the dx version. Only on `dx` itself. |
| `--workspace <dir>` | Run in another workspace. |
| `-q`, `--quiet` | Hide summaries. |
| `-v`, `--verbose` | Show more logs. |
| `--color auto\|always\|never` | Color output. Default `auto`. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. Takes `--output_base=<path>` or `--output_user_root=<path>`. |

## Shared Flags

These flags mean the same thing on every command that takes them. The command
pages list the rest.

| Flag | What it does | Commands |
| --- | --- | --- |
| `-o`, `--output text\|json` | Output format. See [Output](#output). | Every command except `deploy` and `completion`. |
| `--report <format>=<dest>` | Write a report file. Repeatable. | `build`, `test`, `coverage`, `lint`, `typecheck`, `check`, `security`, `license`. |
| `--fail-on info\|warning\|error` | Lowest finding severity that fails the run. Default `warning`. | `lint`, `typecheck`, `format`, `check`, `security`, `license`, `coverage`, `update`. |
| `--apply` | Write the changes instead of only checking. | `lint`, `typecheck`, `format`, `generate`, `check`, `update`, `deploy`, `init`, `upgrade`, `worktree`. |
| `--diff` | Print the edits as a patch. | `lint`, `typecheck`, `format`, `generate`, `check`. |
| `--here` | Scope to the current directory tree. | See [Scopes](#scopes). |
| `--affected` | Scope to what your changes reach. | See [Scopes](#scopes). |
| `--offline` | Use no network. | `security`, `license`, `update`. |
| `--frozen` | Change no manifest or lock file. | `security`, `license`, `update`. |
| `--debug`, `--release` | Build in debug or release mode. | `build`, `test`, `run`, `deploy`, `watch`. |
| `--timings` | Print where build time went. | `build`, `test`, `coverage`, `run`. |

`dx watch` takes the flags of the command it watches.

## Reports

`--report <format>=<dest>` writes one report file. Pass it again for more.
A relative destination starts at the workspace root. Its parent directory must
already exist.

```sh
dx lint //... --report sarif=out/lint.sarif
dx test //... --report junit=out/junit.xml --report failures=out/failures.json
```

| Command | Formats |
| --- | --- |
| `build` | `failures` |
| `test` | `junit`, `failures`, `results` |
| `coverage` | `lcov`, `sources`, `failures`, `results` |
| `lint`, `typecheck`, `check`, `security` | `sarif` |
| `license` | `sarif`, `spdx`, `cyclonedx` |

## Output

`--output text` prints for people. It is the default.

`--output json` prints one JSON object per line on stdout. Logs go to stderr.

```sh
dx lint //... --output=json
```

- Every object has an `event` name and a `schema` with `major` and `minor`.
- The stream starts with `command_started` and ends with `command_finished`.
- `command_finished` carries `exit_code` and `status`: `ok` for exit code 0,
  `failed` otherwise.
- Commands that run Bazel write events while they run. `dx <command> --help`
  marks them.
- Accept added fields and any `minor`. Reject a `major` you do not know.

The schema is
[`cli/output/schema/events.schema.json`](https://github.com/devhusdk/rules_dx/blob/main/cli/output/schema/events.schema.json).

`dx deploy` and `dx completion` print text only.

When a coding agent runs dx, the default output is `json`. dx sees an agent
when one of these is set to a non-empty value: `CLAUDECODE`,
`CODEX_THREAD_ID`, `CODEX_SANDBOX`, `CURSOR_AGENT`, `GEMINI_CLI`, `QWEN_CODE`,
`AMP_CURRENT_THREAD_ID`, `AUGMENT_AGENT`, `OPENCODE`, `COPILOT_CLI`, `AI_AGENT`,
`AGENT` or `GOOSE_TERMINAL`. In CI this default is
off. More for agents: [`dx worktree`](worktree.md).

## Exit Codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | A check failed, or the command failed. |
| `2` | Usage error: a bad flag, scope or owner. |
| `3` | Infrastructure failure, such as a host I/O error. |
| Bazel's code | Bazel failed. `build`, `test`, `coverage`, `run` and the other commands whose help says so pass Bazel's code on. `lint`, `typecheck` and `format` exit `1` instead. |
| `1` after success | A dx-owned Bazel call lost Bazel state. See [Bazel State Loss](#bazel-state-loss). |
| `101` | dx crashed. |
| `128` plus the signal | A signal stopped dx. Ctrl-C gives `130`. |

## Bazel State Loss

dx reads the stderr and build event file of every Bazel call it runs. When
Bazel throws away server or analysis state, dx prints a `dx: error:` line on
stderr and, with `--output json`, a `diagnostic` event with `severity`
`error`, `tool` `bazel` and one of these `rule` values before
`command_finished`:

| Rule | Bazel event |
| --- | --- |
| `bazel_server_restarted` | Bazel killed its server: the startup options differ, the server runs another Bazel version, or it did not respond. The message names the options only in the old and only in the new server. |
| `bazel_analysis_discarded` | Bazel discarded its analysis cache: a build option changed, or `--discard_analysis_cache` ran before. The message names the changed options. |
| `bazel_action_conflict` | Two actions write the same file, or one output path is a prefix of another. |

The message names the Bazel command, such as `bazel build`.

A finding fails the command with exit code `1` when dx caused it: any Bazel
call after dx's first one in the run, and every call when the dx shim started
dx through `bazel run`. dx's first Bazel call in a run only reports. A
`bazel_analysis_discarded` finding fails only after an earlier `build`, `test`,
`coverage`, `run`, `cquery` or `aquery` call of the run. `command_finished` then keeps `exit_code` `0`, and
`diagnostics.error` counts the finding.

A `dx lint --platforms` host build that discards the analysis cache when only
`--platforms` changed is not a finding. Neither is a discard caused
only by switching between coverage and plain runs, when the changed options are
`--collect_code_coverage` and, at most, `--instrument_test_targets` and
`--instrumentation_filter`.

## Disk Space

Before each Bazel run, dx checks free space on the workspace, the Bazel output
base (where Bazel keeps its build outputs), the temp directory and your home
directory. Under 20 GiB free, it prints a `disk_low` line to stderr and keeps
going. Set `DX_DISK_WARN_BELOW_BYTES` to change the threshold. Free space with:

```sh
dx worktree prune --apply
```

Under `--config=ci`, the `.dx/bazelrc` preset of `dx init` drops repository
contents cache entries unused for 60 days. The preset also bounds the repository
cache downloads with
`--experimental_repository_cache_gc_max_size=30G` and
`--experimental_repository_cache_gc_max_age=30d`, and the repository contents
cache with `--repo_contents_cache_gc_max_size=80G`. When `dx` runs Bazel, it
replaces that limit with one sized to the filesystem that holds the repository
contents cache, on Linux, macOS and Windows alike: a quarter of its total size,
at least 1 GiB. Free space does not change the limit, so the flags `dx` passes
stay the same from one command to the next. Bazel limits the file contents, and
the many small files of fetched repositories take about 3% more on disk. It also
sets `--repo_contents_cache_gc_idle_delay=2m` and
`--experimental_repository_cache_gc_idle_delay=2m`, so both caches are
collected once the server has idled for 2 minutes. The size limit keeps
repository contents cache entries used in the last 3 hours
(`--repo_contents_cache_gc_keep_recent=3h`, off under `--config=ci`), and while
the disk has less than 50 GB free, Bazel deletes the least recently used
entries, recent ones included (`--repo_contents_cache_gc_min_free_space=50G`).
On a disk where an eighth of the total size is less than that, as on CI
runners, `dx` lowers the free space floor to that eighth. `dx` skips both when
the cache is on a network filesystem or the filesystem does not answer within
half a second, and a `--repo_contents_cache_gc_max_size` or
`--repo_contents_cache_gc_min_free_space` that you set in a bazelrc or on the
command line wins. Neither flag is part of the keys of the `dx` graph and
baseline caches. With
`--experimental_repo_contents_cache_read_only`, a fetched repository becomes
read-only when it enters the repository contents cache, so a build cannot edit
the shared copy through `external/`. A build step that writes into an external
repository fails with a permission error; copy the files into its output
instead. This has no effect on Windows. `dx` passes the repository cache flags for its own
build. The `disk_low` line is not printed under `CI=true`.

## Environment

A flag on the command line wins over these.

| Variable | What it does |
| --- | --- |
| `DX_OUTPUT=<mode>` | Default for `--output`. |
| `DX_BUILD_SLOT_MEMORY=<size>` | Memory planned per `dx worktree` lane. Default `8g`. |
| `DX_DISK_WARN_BELOW_BYTES=<bytes>` | Overrides the low-disk notice threshold in bytes. Default 20 GiB. |
| `DX_STOP_AT=<seconds>` | Unix time at which dx stops the run as on Ctrl-C, kills what still runs after 10 seconds, writes its results and the `--affected` baseline, and exits non-zero. |
| `DX_AGENT_BYPASS=1` | Turns worktree slot-cap and lease refusals into warnings, in `dx worktree` and in commands run in a leased slot. `dx worktree hook guard` sets it in `bypassPermissions` mode. See [bypass mode](worktree.md#bypass-mode). |
| `NO_COLOR=<non-empty>` | Turn off color in `auto` mode. |
| `BUILD_WORKSPACE_DIRECTORY=<dir>` | Where dx starts looking for the workspace under `bazel run`. |
| `BUILD_WORKING_DIRECTORY=<dir>` | Your current directory under `bazel run`, for `--here` and a relative `worktree release <path>`. |

In CI, dx ignores `DX_OUTPUT`. Flags still work.

## Global Shim

The shim is the global `dx` binary you put on your PATH. Build it from
`//cli/shim`, or install it from a release. It runs the dx version your
workspace names, and never edits the workspace.

```sh
dx build //...
dx shim where
```

How it picks and runs dx:

1. The version is `DX_VERSION` when set. Otherwise it is the version in the
   single one-line `bazel_dep(name = "rules_dx", version = "X")` in the
   nearest `MODULE.bazel` above your current directory. It must be plain
   semver. With no `MODULE.bazel` and no `DX_VERSION`, the shim stops; run
   `DX_VERSION=<v> dx init` to start a project.
2. The binary is `<cache>/bin/<version>/dx-<os>-<arch>` (`.exe` on Windows).
   A cached binary runs with no network access.
3. A missing binary is downloaded from the GitHub release and checked against
   the release `.sha256` file. A binary that does not match is deleted and
   never run.
4. The shim builds dx from source and runs
   `bazel run @rules_dx//:dx -- ...` when any `module_name = "rules_dx"`
   `local_path_override`, `git_override` or `archive_override` exists, or
   there is no `bazel_dep` line, or the dep spans several lines or is not a
   literal. In the rules_dx repo itself it
   runs `bazel build //cli/cli:dx` and then `bazel-bin/cli/cli/dx`. It skips
   Bazel when nothing changed since that build: the same files in the
   checkout, rc files, `BAZEL*` variables and startup options, and the same
   built binary. It keeps that record in `.dx/local/launcher`. The one exception
   is `dx worktree ...` in the main checkout, where `.git` is a directory:
   the shim copies the committed `HEAD` tree to `<cache>/source/<id>/src`,
   runs `bazel --max_idle_secs=600 build //cli/cli:dx` there, and runs
   that binary. It rebuilds whenever `HEAD` changes. The Bazel server stays
   up for 10 idle minutes, so a rebuild soon after a commit takes seconds.
   `dx worktree prune` cleans these builds up. Bazel never runs in the main checkout itself.
   This repo never uses a prebuilt dx.
5. The shim runs the binary with the same arguments, stdin, stdout and stderr,
   and sets `DX_SHIM=1`.

Shim commands:

- `dx shim version` prints `dx-shim <version>`.
- `dx shim where` prints the dx version, where it came from (`DX_VERSION`,
  `MODULE.bazel` or `bazel`), the binary path, and whether it is cached. It
  never downloads.

The dx binary itself rejects `shim` as a command name.

```sh
dx status
```

`dx status` warns on the `shim` check when `DX_SHIM` is unset, which means the
full dx ran directly. Put the shim on your PATH as `dx` instead.

Shim environment:

- `DX_VERSION=<semver>`: run this version instead of the `MODULE.bazel`
  version.
- `DX_CACHE_DIR=<dir>`: cache root, an absolute path. Otherwise
  `$XDG_CACHE_HOME/dx` when that is absolute, then `~/.cache/dx`
  (`%USERPROFILE%\.cache\dx` on Windows). Empty values count as unset.
- `DX_RELEASE_BASE_URL=<url>`: download from `<url>/v<version>/<asset>`
  instead of the GitHub release. It must be `https://` with a host and no
  credentials, or `http://` to `127.0.0.1`, `[::1]` or `localhost`. With
  `DX_VERSION`, the shim fully trusts this server and its `.sha256` files.

Shim errors print one `dx: ` line on stderr. Shim exit codes:

- `0`: success.
- `2`: usage error: a bad `DX_VERSION`, a bad `DX_RELEASE_BASE_URL`, a
  relative `DX_CACHE_DIR`, `HOME` or `USERPROFILE`, or an unknown `dx shim`
  command.
- `1`: any other failure: no binary for your platform, a failed
  download, a sha256 mismatch, or a cache it cannot write.
- Otherwise the exit code or signal is the dx binary's own.

## Main Entry Points

Binary and test rules pick the source file they run the same way, unless you
set `main`:

1. The source named `<name>.<ext>`, where `<name>` is the target name.
2. Otherwise, the only file in `srcs`.
3. Otherwise, the rule fails and asks you to set `main`.

dx lints `main` with the target's sources, unless you set it to a label.

## Supported Surface

`@rules_dx//dx/launch:dx` runs every command. You load rules from the files below. Every
other file is private: do not load it or depend on it.

rules_dx needs the patched Bazel that `.bazelversion` names. Any other Bazel
stops at the `--rules_dx_requires_patched_bazel` flag in `.dx/bazelrc`.

Language rules:

- `@rules_dx//android:defs.bzl`: Android libraries.
- `@rules_dx//ansible:defs.bzl`: Ansible.
- `@rules_dx//api_spec:defs.bzl`: OpenAPI and AsyncAPI specs.
- `@rules_dx//api_spec:proto.bzl`: `api_spec_protobuf_doc_shard` for Protobuf API docs.
- `@rules_dx//apple:defs.bzl`: iOS apps, tests, frameworks and libraries, and macOS apps.
- `@rules_dx//asciidoc:defs.bzl`: AsciiDoc.
- `@rules_dx//astro:defs.bzl`: Astro.
- `@rules_dx//avro:defs.bzl`: Avro.
- `@rules_dx//bicep:defs.bzl`: Bicep.
- `@rules_dx//capnproto:defs.bzl`: Cap'n Proto.
- `@rules_dx//cc:defs.bzl`: C and C++.
- `@rules_dx//cloudformation:defs.bzl`: CloudFormation.
- `@rules_dx//cmake:defs.bzl`: CMake files.
- `@rules_dx//core:defs.bzl`: CUE, Gherkin, HTML templates, Jsonnet, Jupyter, LaTeX, Nix, Pkl, Typst, XML, YAML.
- `@rules_dx//csharp:defs.bzl`: C#.
- `@rules_dx//cuda:defs.bzl`: CUDA.
- `@rules_dx//d:defs.bzl`: D.
- `@rules_dx//dart:defs.bzl`: Dart.
- `@rules_dx//dockerfile:defs.bzl`: Dockerfiles.
- `@rules_dx//elixir:defs.bzl`: Elixir.
- `@rules_dx//erlang:defs.bzl`: Erlang.
- `@rules_dx//flatbuffers:defs.bzl`: FlatBuffers.
- `@rules_dx//flutter:defs.bzl`: Flutter.
- `@rules_dx//fortran:defs.bzl`: Fortran.
- `@rules_dx//fsharp:defs.bzl`: F#.
- `@rules_dx//go:defs.bzl`: Go.
- `@rules_dx//haskell:defs.bzl`: Haskell.
- `@rules_dx//helm:defs.bzl`: Helm charts.
- `@rules_dx//java:defs.bzl`: Java.
- `@rules_dx//javascript:defs.bzl`: JavaScript.
- `@rules_dx//julia:defs.bzl`: Julia.
- `@rules_dx//kotlin:defs.bzl`: Kotlin.
- `@rules_dx//kubernetes:defs.bzl`: Kubernetes.
- `@rules_dx//lua:defs.bzl`: Lua.
- `@rules_dx//make:defs.bzl`: Makefiles.
- `@rules_dx//mdx:defs.bzl`: MDX.
- `@rules_dx//ocaml:defs.bzl`: OCaml.
- `@rules_dx//perl:defs.bzl`: Perl.
- `@rules_dx//php:defs.bzl`: PHP.
- `@rules_dx//powershell:defs.bzl`: PowerShell.
- `@rules_dx//python:defs.bzl`: Python.
- `@rules_dx//qt:defs.bzl`: Qt.
- `@rules_dx//rego:defs.bzl`: Rego.
- `@rules_dx//rst:defs.bzl`: reStructuredText.
- `@rules_dx//ruby:defs.bzl`: Ruby.
- `@rules_dx//rust:defs.bzl`: Rust.
- `@rules_dx//scala:defs.bzl`: Scala.
- `@rules_dx//sql:defs.bzl`: SQL.
- `@rules_dx//svelte:defs.bzl`: Svelte.
- `@rules_dx//swift:defs.bzl`: Swift.
- `@rules_dx//terraform:defs.bzl`: Terraform.
- `@rules_dx//thrift:defs.bzl`: Thrift.
- `@rules_dx//typescript:defs.bzl`: TypeScript.
- `@rules_dx//vue:defs.bzl`: Vue.
- `@rules_dx//zig:defs.bzl`: Zig.

Packaging and deploy:

- `@rules_dx//android:defs.bzl`: APKs, App Bundles and adb.
- `@rules_dx//appimage:defs.bzl`: AppImage bundles.
- `@rules_dx//apple:defs.bzl`: signed iOS IPA export, macOS app signing and notarization, and the iOS simulator.
- `@rules_dx//deploy:defs.bzl`: deploy rules, release archives and offline bundles.
- `@rules_dx//msix:defs.bzl`: MSIX packages.

Module extensions, for `use_extension` in `MODULE.bazel`:

- `@rules_dx//core:extensions.bzl`: `dx_pins`, `dx_licenses` and `dx_prebuilt`.
- `@rules_dx//android:extensions.bzl`: Android SDK and NDK toolchain.
- `@rules_dx//apple:extensions.bzl`: the Xcode license gate for Apple rules.
- `@rules_dx//cuda:extensions.bzl`: CUDA toolchain.
- `@rules_dx//elixir:extensions.bzl`: Hex packages for Elixir.
- `@rules_dx//msix:extensions.bzl`: MSIX tools.
- `@rules_dx//powershell:extensions.bzl`: PowerShell Gallery modules.
- `@rules_dx//qt:extensions.bzl`: Qt SDK.
- `@rules_dx//<language>:extensions.bzl`: the language's own extensions, for
  `ansible`, `avro`, `bicep`, `csharp`, `d`, `dart`, `dotnet`, `flutter`,
  `fortran`, `go`, `haskell`, `java`, `julia`, `ocaml`, `perl`, `php`,
  `ruby`, `swift` and `zig`.

API docs:

- `@rules_dx//<language>:defs.bzl`: the language's API doc shard, and
  `rust_docs_site` for `rust`.
- `@rules_dx//core:defs.bzl`: `docs_site`, which builds a docs site from API
  doc shards, and the `lua_doc_shard` and `php_doc_shard` rules.

Quality config:

- `@rules_dx//core:defs.bzl`: native linter and formatter configs.

### Rule names

dx names rules `<language>_<kind>`, so `py_library` is `python_library`,
`ts_project` is `typescript_library` and `kt_jvm_library` is `kotlin_library`.
This table maps each upstream rule to the dx rule that wraps it. Rows with an
empty upstream column are dx's own rules. rules_dx implements the Erlang and
Elixir rules itself, so those rows only map the old labels: you don't need the
upstream modules in `MODULE.bazel`.

| Upstream load | Upstream rule | dx load | dx rule |
| --- | --- | --- | --- |
| `@rules_android//rules:rules.bzl` | `android_library` | `@rules_dx//android:defs.bzl` | `android_java_library` |
| `@rules_kotlin//kotlin:android.bzl` | `kt_android_library` | `@rules_dx//android:defs.bzl` | `android_kotlin_library` |
| `@rules_apple//apple:ios.bzl` | `ios_application` | `@rules_dx//apple:defs.bzl` | `apple_ios_app` |
| `@rules_apple//apple:ios.bzl` | `ios_unit_test` | `@rules_dx//apple:defs.bzl` | `apple_ios_app_test` |
| `@rules_apple//apple:apple.bzl` | `apple_xcframework` | `@rules_dx//apple:defs.bzl` | `apple_ios_xcframework` |
| `@rules_apple//apple:apple.bzl` | `apple_dynamic_xcframework_import` | `@rules_dx//apple:defs.bzl` | `apple_dynamic_xcframework_import` |
| `@rules_apple//apple:macos.bzl` | `macos_application` | `@rules_dx//apple:defs.bzl` | `apple_macos_app` |
| `@rules_cc//cc:defs.bzl` | `cc_binary`, `cc_library`, `cc_test` | `@rules_dx//cc:defs.bzl` | `cc_binary`, `cc_library`, `cc_test` |
| `@rules_cc//cc:objc_library.bzl` | `objc_library` | `@rules_dx//cc:defs.bzl` | `cc_objc_library` |
| `@rules_dotnet//dotnet:defs.bzl` | `csharp_binary`, `csharp_library`, `csharp_test` | `@rules_dx//csharp:defs.bzl` | `csharp_binary`, `csharp_library`, `csharp_test` |
| `@rules_cuda//cuda:defs.bzl` | `cuda_library`, `cuda_objects` | `@rules_dx//cuda:defs.bzl` | `cuda_library`, `cuda_objects` |
| `@rules_d//d:defs.bzl` | `d_binary`, `d_library`, `d_test` | `@rules_dx//d:defs.bzl` | `d_binary`, `d_library`, `d_test` |
| `@rules_elixir//:elixir_app.bzl` | `elixir_app` | `@rules_dx//elixir:defs.bzl` | `elixir_app` |
| `@rules_elixir//:ex_unit_test.bzl` | `ex_unit_test` | `@rules_dx//elixir:defs.bzl` | `elixir_test` |
| `@rules_erlang//:erlang_app.bzl` | `erlang_app`, `test_erlang_app` | `@rules_dx//erlang:defs.bzl` | `erlang_app`, `erlang_test_app` |
| `@rules_erlang//:ct.bzl` | `ct_suite` | `@rules_dx//erlang:defs.bzl` | `erlang_ct_suite_test` |
| `@rules_erlang//:erlang_bytecode2.bzl` | `erlang_bytecode` | `@rules_dx//erlang:defs.bzl` | `erlang_bytecode` |
| `@rules_erlang//:escript.bzl` | `escript_archive` | `@rules_dx//erlang:defs.bzl` | `erlang_escript_archive` |
| `@rules_erlang//:eunit2.bzl` | `eunit` | `@rules_dx//erlang:defs.bzl` | `erlang_eunit_test` |
| `@rules_dotnet//dotnet:defs.bzl` | `fsharp_binary`, `fsharp_library`, `fsharp_test` | `@rules_dx//fsharp:defs.bzl` | `fsharp_binary`, `fsharp_library`, `fsharp_test` |
| `@rules_go//go:def.bzl` | `go_binary`, `go_library`, `go_test` | `@rules_dx//go:defs.bzl` | `go_binary`, `go_library`, `go_test` |
| `@rules_haskell//haskell:defs.bzl` | `haskell_binary`, `haskell_library`, `haskell_test` | `@rules_dx//haskell:defs.bzl` | `haskell_binary`, `haskell_library`, `haskell_test` |
| `@rules_java//java:defs.bzl` | `java_binary`, `java_library`, `java_test` | `@rules_dx//java:defs.bzl` | `java_binary`, `java_library`, `java_test` |
| `@aspect_rules_js//js:defs.bzl` | `js_binary` | `@rules_dx//javascript:defs.bzl` | `javascript_binary` |
| `@aspect_rules_js//js:defs.bzl` | `js_library` | `@rules_dx//javascript:defs.bzl` | `javascript_library` |
| `@aspect_rules_js//js:defs.bzl` | `js_test` | `@rules_dx//javascript:defs.bzl` | `javascript_test` |
| `@aspect_rules_jest//jest:defs.bzl` | `jest_test` | `@rules_dx//javascript:defs.bzl` | `javascript_test` |
| `@rules_julia//julia:defs.bzl` | `julia_binary`, `julia_library`, `julia_test` | `@rules_dx//julia:defs.bzl` | `julia_binary`, `julia_library`, `julia_test` |
| `@rules_kotlin//kotlin:jvm.bzl` | `kt_jvm_binary`, `kt_jvm_library`, `kt_jvm_test` | `@rules_dx//kotlin:defs.bzl` | `kotlin_binary`, `kotlin_library`, `kotlin_test` |
| `@rules_perl//perl:defs.bzl` | `perl_binary`, `perl_library`, `perl_test` | `@rules_dx//perl:defs.bzl` | `perl_binary`, `perl_library`, `perl_test` |
| `@rules_powershell//powershell:defs.bzl` | `pwsh_binary`, `pwsh_library`, `pwsh_test` | `@rules_dx//powershell:defs.bzl` | `powershell_binary`, `powershell_library`, `powershell_test` |
| `@rules_py//py:defs.bzl` | `py_binary` | `@rules_dx//python:defs.bzl` | `python_binary` |
| `@rules_py//py:defs.bzl` | `py_library` | `@rules_dx//python:defs.bzl` | `python_library` |
| `@rules_py//py:defs.bzl` | `py_test`, `py_pytest_test` | `@rules_dx//python:defs.bzl` | `python_test` |
| `@rules_ruby//ruby:defs.bzl` | `rb_binary`, `rb_library`, `rb_test` | `@rules_dx//ruby:defs.bzl` | `ruby_binary`, `ruby_library`, `ruby_test` |
| `@rules_rust//rust:defs.bzl` | `rust_binary`, `rust_library`, `rust_proc_macro`, `rust_shared_library`, `rust_static_library`, `rust_test` | `@rules_dx//rust:defs.bzl` | same names |
| `@rules_scala//scala:scala.bzl` | `scala_binary`, `scala_library`, `scala_test` | `@rules_dx//scala:defs.bzl` | `scala_binary`, `scala_library`, `scala_test` |
| `@aspect_rules_js//js:defs.bzl` | `js_binary` | `@rules_dx//typescript:defs.bzl` | `typescript_binary` |
| `@aspect_rules_ts//ts:defs.bzl` | `ts_project` | `@rules_dx//typescript:defs.bzl` | `typescript_library` |
| `@aspect_rules_js//js:defs.bzl` | `js_test` | `@rules_dx//typescript:defs.bzl` | `typescript_test` |
| `@aspect_rules_jest//jest:defs.bzl` | `jest_test` | `@rules_dx//typescript:defs.bzl` | `typescript_test` |
| `@aspect_rules_js//js:defs.bzl` | `js_library` | `@rules_dx//vue:defs.bzl` | `vue_library` |
| `@rules_zig//zig:defs.bzl` | `zig_binary`, `zig_library`, `zig_test` | `@rules_dx//zig:defs.bzl` | `zig_binary`, `zig_library`, `zig_test` |
|  |  | `@rules_dx//android:defs.bzl` | `android_adb_install` |
|  |  | `@rules_dx//android:defs.bzl` | `android_adb_log` |
|  |  | `@rules_dx//android:defs.bzl` | `android_adb_start` |
|  |  | `@rules_dx//android:defs.bzl` | `android_apk_set` |
|  |  | `@rules_dx//android:defs.bzl` | `android_check` |
|  |  | `@rules_dx//android:defs.bzl` | `android_native_library` |
|  |  | `@rules_dx//android:defs.bzl` | `android_rust_apk` |
|  |  | `@rules_dx//android:defs.bzl` | `android_sign` |
|  |  | `@rules_dx//ansible:defs.bzl` | `ansible_library` |
|  |  | `@rules_dx//api_spec:defs.bzl` | `api_spec_go_client` |
|  |  | `@rules_dx//api_spec:defs.bzl` | `api_spec_library` |
|  |  | `@rules_dx//api_spec:defs.bzl` | `api_spec_python_client` |
|  |  | `@rules_dx//api_spec:defs.bzl` | `api_spec_rust_client` |
|  |  | `@rules_dx//api_spec:defs.bzl` | `api_spec_typescript_client` |
|  |  | `@rules_dx//api_spec:proto.bzl` | `api_spec_protobuf_doc_shard` |
|  |  | `@rules_dx//appimage:defs.bzl` | `AppImageInfo` |
|  |  | `@rules_dx//appimage:defs.bzl` | `appimage_package` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_ios_export` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_ios_lib` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_macos_notarize` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_macos_sign` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_simulator_boot` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_simulator_install` |
|  |  | `@rules_dx//apple:defs.bzl` | `apple_simulator_launch` |
|  |  | `@rules_dx//asciidoc:defs.bzl` | `asciidoc_library` |
|  |  | `@rules_dx//astro:defs.bzl` | `astro_build` |
|  |  | `@rules_dx//astro:defs.bzl` | `astro_doc_shard` |
|  |  | `@rules_dx//astro:defs.bzl` | `astro_library` |
|  |  | `@rules_dx//astro:defs.bzl` | `astro_test` |
|  |  | `@rules_dx//avro:defs.bzl` | `avro_cc_library` |
|  |  | `@rules_dx//avro:defs.bzl` | `avro_doc_shard` |
|  |  | `@rules_dx//avro:defs.bzl` | `avro_java_library` |
|  |  | `@rules_dx//avro:defs.bzl` | `avro_library` |
|  |  | `@rules_dx//bicep:defs.bzl` | `bicep_library` |
|  |  | `@rules_dx//bicep:defs.bzl` | `bicep_registry_module` |
|  |  | `@rules_dx//capnproto:defs.bzl` | `capnproto_cc_library` |
|  |  | `@rules_dx//capnproto:defs.bzl` | `capnproto_java_library` |
|  |  | `@rules_dx//capnproto:defs.bzl` | `capnproto_library` |
|  |  | `@rules_dx//capnproto:defs.bzl` | `capnproto_rust_library` |
|  |  | `@rules_dx//cc:defs.bzl` | `cc_bench` |
|  |  | `@rules_dx//cc:defs.bzl` | `cc_doc_shard` |
|  |  | `@rules_dx//cc:defs.bzl` | `cc_fuzz_test` |
|  |  | `@rules_dx//cloudformation:defs.bzl` | `cloudformation_library` |
|  |  | `@rules_dx//cmake:defs.bzl` | `cmake_library` |
|  |  | `@rules_dx//csharp:defs.bzl` | `csharp_bench` |
|  |  | `@rules_dx//csharp:defs.bzl` | `csharp_doc_shard` |
|  |  | `@rules_dx//csharp:defs.bzl` | `csharp_fuzz_test` |
|  |  | `@rules_dx//csharp:proto.bzl` | `csharp_proto_library` |
|  |  | `@rules_dx//cuda:defs.bzl` | `cuda_binary` |
|  |  | `@rules_dx//cuda:defs.bzl` | `cuda_component_library` |
|  |  | `@rules_dx//cuda:defs.bzl` | `cuda_doc_shard` |
|  |  | `@rules_dx//cuda:defs.bzl` | `cuda_test` |
|  |  | `@rules_dx//d:defs.bzl` | `d_bench` |
|  |  | `@rules_dx//d:defs.bzl` | `d_doc_shard` |
|  |  | `@rules_dx//d:defs.bzl` | `d_fuzz_test` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_bench` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_binary` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_codegen` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_config` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_doc_shard` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_js_binary` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_library` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_package_metadata` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_test` |
|  |  | `@rules_dx//dart:defs.bzl` | `dart_wasm_binary` |
|  |  | `@rules_dx//dockerfile:defs.bzl` | `dockerfile_library` |
|  |  | `@rules_dx//elixir:defs.bzl` | `elixir_bench` |
|  |  | `@rules_dx//elixir:defs.bzl` | `elixir_doc_shard` |
|  |  | `@rules_dx//elixir:defs.bzl` | `elixir_escript_archive` |
|  |  | `@rules_dx//elixir:defs.bzl` | `elixir_escript_headers` |
|  |  | `@rules_dx//erlang:defs.bzl` | `erlang_bench` |
|  |  | `@rules_dx//erlang:defs.bzl` | `erlang_doc_shard` |
|  |  | `@rules_dx//erlang:defs.bzl` | `erlang_erlc_opts` |
|  |  | `@rules_dx//erlang:defs.bzl` | `erlang_nif` |
|  |  | `@rules_dx//erlang:defs.bzl` | `erlang_release` |
|  |  | `@rules_dx//erlang:defs.bzl` | `erlang_xrl_yrl` |
|  |  | `@rules_dx//flatbuffers:defs.bzl` | `flatbuffers_cc_library` |
|  |  | `@rules_dx//flatbuffers:defs.bzl` | `flatbuffers_conform_test` |
|  |  | `@rules_dx//flatbuffers:defs.bzl` | `flatbuffers_java_library` |
|  |  | `@rules_dx//flatbuffers:defs.bzl` | `flatbuffers_library` |
|  |  | `@rules_dx//flatbuffers:defs.bzl` | `flatbuffers_rust_library` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_android_app` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_application` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_font` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_font_family` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_gen_l10n` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_ios_app` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_library` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_test` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_web_app` |
|  |  | `@rules_dx//flutter:defs.bzl` | `flutter_web_bundle` |
|  |  | `@rules_dx//fortran:defs.bzl` | `fortran_binary` |
|  |  | `@rules_dx//fortran:defs.bzl` | `fortran_doc_shard` |
|  |  | `@rules_dx//fortran:defs.bzl` | `fortran_library` |
|  |  | `@rules_dx//fortran:defs.bzl` | `fortran_test` |
|  |  | `@rules_dx//fsharp:defs.bzl` | `fsharp_bench` |
|  |  | `@rules_dx//fsharp:defs.bzl` | `fsharp_doc_shard` |
|  |  | `@rules_dx//fsharp:defs.bzl` | `fsharp_fuzz_test` |
|  |  | `@rules_dx//go:defs.bzl` | `go_bench` |
|  |  | `@rules_dx//go:defs.bzl` | `go_doc_shard` |
|  |  | `@rules_dx//go:defs.bzl` | `go_fuzz_test` |
|  |  | `@rules_dx//haskell:defs.bzl` | `haskell_bench` |
|  |  | `@rules_dx//haskell:defs.bzl` | `haskell_doc_shard` |
|  |  | `@rules_dx//helm:defs.bzl` | `helm_library` |
|  |  | `@rules_dx//java:defs.bzl` | `java_bench` |
|  |  | `@rules_dx//java:defs.bzl` | `java_doc_shard` |
|  |  | `@rules_dx//java:defs.bzl` | `java_fuzz_test` |
|  |  | `@rules_dx//javascript:defs.bzl` | `javascript_bench` |
|  |  | `@rules_dx//javascript:defs.bzl` | `javascript_doc_shard` |
|  |  | `@rules_dx//javascript:defs.bzl` | `javascript_fuzz_test` |
|  |  | `@rules_dx//javascript:defs.bzl` | `javascript_wasm_bindgen_library` |
|  |  | `@rules_dx//javascript:defs.bzl` | `javascript_web_app` |
|  |  | `@rules_dx//javascript:defs.bzl` | `javascript_web_bundle` |
|  |  | `@rules_dx//julia:defs.bzl` | `julia_bench` |
|  |  | `@rules_dx//julia:defs.bzl` | `julia_doc_shard` |
|  |  | `@rules_dx//julia:defs.bzl` | `julia_standalone_binary` |
|  |  | `@rules_dx//kotlin:defs.bzl` | `kotlin_bench` |
|  |  | `@rules_dx//kotlin:defs.bzl` | `kotlin_doc_shard` |
|  |  | `@rules_dx//kotlin:defs.bzl` | `kotlin_fuzz_test` |
|  |  | `@rules_dx//kubernetes:defs.bzl` | `kubernetes_library` |
|  |  | `@rules_dx//kubernetes:defs.bzl` | `kubernetes_schemas` |
|  |  | `@rules_dx//lua:defs.bzl` | `lua_bench` |
|  |  | `@rules_dx//lua:defs.bzl` | `lua_binary` |
|  |  | `@rules_dx//lua:defs.bzl` | `lua_library` |
|  |  | `@rules_dx//lua:defs.bzl` | `lua_test` |
|  |  | `@rules_dx//make:defs.bzl` | `make_library` |
|  |  | `@rules_dx//mdx:defs.bzl` | `mdx_build` |
|  |  | `@rules_dx//mdx:defs.bzl` | `mdx_doc_shard` |
|  |  | `@rules_dx//mdx:defs.bzl` | `mdx_library` |
|  |  | `@rules_dx//mdx:defs.bzl` | `mdx_test` |
|  |  | `@rules_dx//msix:defs.bzl` | `msix_package` |
|  |  | `@rules_dx//msix:defs.bzl` | `msix_sign` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_bench` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_binary` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_doc_shard` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_dune_library` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_fuzz_test` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_lex` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_library` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_module` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_signature` |
|  |  | `@rules_dx//ocaml:defs.bzl` | `ocaml_test` |
|  |  | `@rules_dx//perl:defs.bzl` | `perl_bench` |
|  |  | `@rules_dx//perl:defs.bzl` | `perl_doc_shard` |
|  |  | `@rules_dx//php:defs.bzl` | `php_bench` |
|  |  | `@rules_dx//php:defs.bzl` | `php_binary` |
|  |  | `@rules_dx//php:defs.bzl` | `php_library` |
|  |  | `@rules_dx//php:defs.bzl` | `php_test` |
|  |  | `@rules_dx//powershell:defs.bzl` | `powershell_doc_shard` |
|  |  | `@rules_dx//python:defs.bzl` | `python_bench` |
|  |  | `@rules_dx//python:defs.bzl` | `python_doc_shard` |
|  |  | `@rules_dx//python:defs.bzl` | `python_fuzz_test` |
|  |  | `@rules_dx//python:grpc.bzl` | `python_grpc_library` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_bundle` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_cc_binary` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_cc_library` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_cc_test` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_frameworks` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_qml_module` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_rust_cc_library` |
|  |  | `@rules_dx//qt:defs.bzl` | `qt_rust_library` |
|  |  | `@rules_dx//rego:defs.bzl` | `rego_library` |
|  |  | `@rules_dx//rego:defs.bzl` | `rego_test` |
|  |  | `@rules_dx//rst:defs.bzl` | `rst_library` |
|  |  | `@rules_dx//ruby:defs.bzl` | `ruby_bench` |
|  |  | `@rules_dx//ruby:defs.bzl` | `ruby_doc_shard` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_bench` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_binary` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_build_script` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_docs_site` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_fuzz_test` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_library` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_proc_macro` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_shared_library` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_static_library` |
|  |  | `@rules_dx//rust:defs.bzl` | `rust_test` |
|  |  | `@rules_dx//scala:defs.bzl` | `scala_bench` |
|  |  | `@rules_dx//scala:defs.bzl` | `scala_doc_shard` |
|  |  | `@rules_dx//scala:defs.bzl` | `scala_fuzz_test` |
|  |  | `@rules_dx//sql:defs.bzl` | `sql_library` |
|  |  | `@rules_dx//svelte:defs.bzl` | `svelte_build` |
|  |  | `@rules_dx//svelte:defs.bzl` | `svelte_doc_shard` |
|  |  | `@rules_dx//svelte:defs.bzl` | `svelte_library` |
|  |  | `@rules_dx//svelte:defs.bzl` | `svelte_test` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_bench` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_binary` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_doc_shard` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_fuzz_test` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_interop_hint` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_library` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_library_group` |
|  |  | `@rules_dx//swift:defs.bzl` | `swift_test` |
|  |  | `@rules_dx//terraform:defs.bzl` | `terraform_library` |
|  |  | `@rules_dx//terraform:defs.bzl` | `terraform_provider` |
|  |  | `@rules_dx//thrift:defs.bzl` | `thrift_cc_library` |
|  |  | `@rules_dx//thrift:defs.bzl` | `thrift_java_library` |
|  |  | `@rules_dx//thrift:defs.bzl` | `thrift_library` |
|  |  | `@rules_dx//thrift:defs.bzl` | `thrift_rust_library` |
|  |  | `@rules_dx//typescript:defs.bzl` | `typescript_bench` |
|  |  | `@rules_dx//typescript:defs.bzl` | `typescript_config` |
|  |  | `@rules_dx//typescript:defs.bzl` | `typescript_doc_shard` |
|  |  | `@rules_dx//typescript:defs.bzl` | `typescript_fuzz_test` |
|  |  | `@rules_dx//typescript:defs.bzl` | `typescript_playwright_test` |
|  |  | `@rules_dx//typescript:proto.bzl` | `typescript_proto_library` |
|  |  | `@rules_dx//vue:defs.bzl` | `vue_build` |
|  |  | `@rules_dx//vue:defs.bzl` | `vue_doc_shard` |
|  |  | `@rules_dx//vue:defs.bzl` | `vue_test` |
|  |  | `@rules_dx//zig:defs.bzl` | `zig_bench` |
|  |  | `@rules_dx//zig:defs.bzl` | `zig_doc_shard` |

These upstream Erlang attributes have no dx attribute of the same name:

| Upstream rule | Attribute | Use instead |
| --- | --- | --- |
| `escript_archive` | `flat` | `beam`, which puts modules at the top of the archive. `app` packs an application under `<app>/ebin`. |
| `escript_archive` | `drop_hrl` | Leave `hdrs` empty. The escript holds only those headers and the public headers of `app`. |
| `escript_archive` | `out` | The target name. The escript file is named after the target. |
| `ct_suite` | `ez_deps` | The application's `erlang_app`, or its `@hex` target, in `deps`. |
| `ct_suite` | `additional_beam` | `additional_srcs`, which compiles more modules with the suite, or an `erlang_app` in `deps`. |
| `eunit` | `ez_deps` | The application's `erlang_app`, or its `@hex` target, in `deps`. |

## Debuggers

rules_dx does not set up debuggers. It does not download, launch or attach a
debugger, ship Debug Adapter Protocol adapters, or generate debugger configs.
Debug builds and editor language-server settings do not add debugger support.
You can set up an external debugger yourself.
