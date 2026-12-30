# Consumer setup design

This page fixes what a consumer writes to use rules_dx, and what rules_dx writes and carries for them.

## One command

- `dx init --apply` is the only setup command. It runs in an empty directory, a source tree with no Bazel files, and an existing Bazel repo.
- After it exits 0, `dx test //...` passes with no file edited by hand.
- It writes `MODULE.bazel`, `.bazelversion`, `.bazelrc`, the root `BUILD.bazel` and the `dx` launcher when they are missing.
- It detects languages from the `file_extensions` and `manifests` in each `<lang>/lang.json`.
- It runs `dx generate` as its last step. `dx generate` writes every `BUILD.bazel` and every missing lockfile.
- A second run changes no file.
- In an existing Bazel repo it adds what is missing. It never rewrites a stanza that names the same lockfile, SDK or toolchain.

## BUILD files

- A source file belongs to a normal `<name>_library`, `<name>_binary` or `<name>_test`. A home-made kind exists only where no normal rule fits. Both hold in rules_dx too.
- `dx generate` writes the targets, from `MODULE.bazel`, the locks and the files. When these don't give one answer, it fails with a clear error.
- A `# gazelle:` line, in the narrowest package, says only what they can't: which of several answers, a name no lock gives, or a setting such as `dx_cuda_gpu_archs`. Gazelle's `map_kind`, `alias_kind` and `lang`, its test data and deliberately broken fixtures stay.

## Consumer MODULE.bazel

- A consumer has one `bazel_dep`: `rules_dx`. A rule-set user writes `bazel_dep(name = "rules_<lang>")` and needs no dx setup.
- A consumer writes no override, `override_repo`, `inject_repo`, `register_toolchains` or `use_repo_rule` for a rules_dx language.
- Every extension a consumer uses is in `@rules_dx//<lang>:extensions.bzl` or `@rules_dx//core:extensions.bzl`. No consumer names an upstream rule set.
- `dx init` writes two kinds of tag: a dependency hub and a license. A user writes any other tag to change a default.

## Dependency hubs

- For each dependency set of `locks.md`, `dx init` writes one hub tag and its `use_repo`.
- The hub tag takes the lockfile label. It takes no version, url or `sha256`.
- `<lang>/extensions.bzl` holds the hub extension.

## Crate hubs

- `@rules_dx//rust:extensions.bzl` `cargo` is the rules_rs `crate` extension. A hub name is unique across modules, and its `use_repo` name is the hub name, because the hub's `defs.bzl` returns `@<hub>//` label strings.
- A `build.rs` that calls `cc` gets the hermetic compilers from the rules_rust patches. No hub has an annotation for them.

## Patched dependencies

- A consumer resolves from the Bazel Central Registry only. No version is named `<upstream version>.dx.<n>`.
- Each patch is upstream and then in the Bazel Central Registry, or rules_dx code or an extension.
- A patch is a `single_version_override` in the root `MODULE.bazel`. Bazel ignores an override in a non-root module, so `dx generate` copies each patch and override into the consumer's root module.

## Root module

- No `register_toolchains` or `register_execution_platforms` call is `dev_dependency`. A test that needs another toolchain selects it with a transition.
- No public `.bzl` file, and no file it loads, names a repo that only a `dev_dependency` usage brings in. No `<lang>/tests/consumer/` names one.

## Defaults

- Every toolchain and SDK has a default version in `<lang>/pins.json`, with its urls and `sha256`.
- The extension that declares a toolchain or SDK declares the default repos when no module sets a tag. Bazel fetches a repo only when a build needs it.
- A consumer writes a tag only to pick another pinned version. A consumer never writes a `sha256`.
- rules_dx registers every toolchain of every platform in the manifest `platforms`, cross targets included.

## Licenses

- A license is the only setup a user must decide.
- One extension accepts licenses: `dx_licenses` in `core/extensions.bzl`, with the tag `accept(ids = [...], terms_sha256 = {...})`. `terms_sha256` is optional; an id it pins at a hash that differs from the terms in `core/licenses/pins.json` fails with the tag to re-accept. Only root-module tags count.
- No other extension, rule attribute or environment variable accepts a license.
- The manifest `setup.licenses` lists the ids a language needs and the platforms that need them.
- `dx init --accept-license <id>` writes the tag.
- When the detected languages need an id that is neither given nor in `MODULE.bazel`, `dx init` exits non-zero, names the id and the flag, and writes nothing. A module that does not depend on rules_dx needs no license; `dx init --apply` names the missing `bazel_dep` instead.
- A fetch that needs an id that is not accepted fails and names the id.

## Flags

- No language needs a flag to build with its default toolchain. A flag only picks another registered toolchain or a mode.
- A rule that chooses what to build for takes `platforms` and applies a transition. No consumer sets `--platforms`, a minimum OS flag or an SDK version flag.
- A flag Bazel can take only from an rc file is in the manifest `setup.flags`. dx writes it into `.dx/bazelrc` when the workspace has that language's files.
- The `.bazelrc` that `dx init` writes holds the `try-import` line of `.dx/bazelrc`. It holds no other flag.
- Root `.bazelrc` gets language flags from the same generated `.dx/bazelrc`. Each other flag it sets has a reason in `tools/ci/root_flags.json`.

## Platform families

What a consumer writes beyond its sources:

| Family               | `MODULE.bazel`              | Per target                      |
| -------------------- | --------------------------- | ------------------------------- |
| Apple                | `apple-xcode-license`       | `bundle_id`, signing attributes |
| Android              | `android-sdk-license`       | `app_id`, signing attributes    |
| CUDA                 | `cuda-eula`                 | `gpu_archs`                     |
| Qt                   | nothing                     | `modules`                       |
| MSIX                 | `windows-sdk-buildtools`    | identity and signing attributes |
| Any, on Windows      | `visual-studio-build-tools` | nothing                         |
| Every other language | nothing                     | nothing                         |

- An app macro declares its own provisioning target. One call builds one app.

## Manifest

- `setup` is a field of `<lang>/lang.json`. Its keys are `licenses`, `flags`, `hubs`, `cc_toolchains` and `build_settings`.
- `cc_toolchains` is true for a language whose rules need a C or C++ toolchain. rules_dx always registers its own, because its tools need them. Rules that can do without one ask for `OPTIONAL_CC_TOOLCHAINS`, which is empty when languages are detected and none sets `cc_toolchains`. Then nothing fetches it, and a `cc_*` target of the workspace or a Go target with `cgo = True` fails and names `dx init --apply` and `dx.tools(language = "cc")`.
- `build_settings` is true for a language whose rule set has settings that a transition shared by other languages names. When the workspace has a detected language, `.dx/bazelrc` lists every such language it does not have in `DX_LANG_SETTINGS_OFF`, and those transitions leave its settings out.
- `hubs` holds the ecosystem entries that `locks.md` fixes.
- `dx init` reads `setup`. No Rust file repeats an extension label, a tag name or a rule-set version.

## Docs

- The README quickstart is: get the `dx` release binary, run `dx init --apply`. It shows no file to create.
- A generated language page shows the consumer `MODULE.bazel` of its fixture.
- No user page shows an override, a `sha256` or a toolchain registration.

## Tests

- Every language with a rule or macro in `defs.bzl` has `<lang>/tests/consumer/`: the smallest sources that build one target and run one test, with no third-party package.
- The directory holds the sources and the files `dx init --apply` writes for them: `BUILD.bazel`, and `MODULE.bazel`, stored as `consumer.MODULE.bazel` only when it differs from `tools/testing/consumer/consumer_module.tmpl`.
- Its `BUILD.bazel` is a package of the main module and loads `@rules_dx//<lang>:defs.bzl`. Its targets are in-graph fixtures in the default set.
- One unit test per language copies the sources under `TEST_TMPDIR`, runs `dx init --apply` with a fake Bazel and the Gazelle binary from runfiles, and compares the files, skipping targets of only init files.
- These tests start no Bazel server.
