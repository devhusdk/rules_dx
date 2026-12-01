# Consumer setup design

This page fixes what a consumer writes to use rules_dx, and what rules_dx writes and carries for them. `dx init`, the root `MODULE.bazel`, the language extensions, the README and the release follow it.

## One command

- `dx init --apply` is the only setup command. It runs in an empty directory, a source tree with no Bazel files, and an existing Bazel repo.
- After it exits 0, `tools/dx test //...` passes with no file edited by hand.
- It writes `MODULE.bazel`, `.bazelversion`, `.bazelrc`, the root `BUILD.bazel` and the `tools/dx` launcher when they are missing.
- It detects languages from the `file_extensions` and `manifests` in each `<lang>/lang.json`.
- It runs `dx generate` as its last step. `dx generate` writes every `BUILD.bazel` and every missing lockfile.
- A second run changes no file.
- In an existing Bazel repo it adds what is missing. It never rewrites a stanza that names the same lockfile, SDK or toolchain.

## Consumer MODULE.bazel

- A consumer has one `bazel_dep`: `rules_dx`. A rule-set user writes `bazel_dep(name = "rules_<lang>")` and needs no dx setup.
- A consumer writes no override, `override_repo`, `inject_repo`, `register_toolchains` or `use_repo_rule` for a rules_dx language.
- Every extension a consumer uses is in `@rules_dx//<lang>:extensions.bzl` or `@rules_dx//core:extensions.bzl`. No consumer names an upstream rule set.
- `dx init` writes three kinds of tag: a dependency hub, the crate hub annotation and a license. A user writes any other tag to change a default.

## Dependency hubs

- For each dependency set of `locks.md`, `dx init` writes one hub tag and its `use_repo`.
- The hub tag takes the lockfile label. It takes no version, url or `sha256`.
- `<lang>/extensions.bzl` holds the hub extension.

## Crate hubs

- `@rules_dx//rust:extensions.bzl` `cargo` is the `crate` extension of `//third_party/rules_rust/crate_universe:extensions.bzl`. Its crate BUILD files pass `NO_COVERAGE_FEATURES` to `cargo_build_script`.
- A consumer hub that builds crates with a `build.rs` that calls `cc` adds one annotation next to its `cargo.from_cargo` tag:

```starlark
cargo.annotation(
    build_script_env = {
        "CFLAGS": "$(DX_BS_CFLAGS)",
        "CXXFLAGS": "$(DX_BS_CXXFLAGS)",
        "HOST_AR": "$(DX_BS_HOST_AR)",
        "HOST_CC": "$(DX_BS_HOST_CC)",
        "HOST_CFLAGS": "$(DX_BS_HOST_CFLAGS)",
        "HOST_CXX": "$(DX_BS_HOST_CXX)",
        "HOST_CXXFLAGS": "$(DX_BS_HOST_CXXFLAGS)",
        "TARGET_AR": "$(DX_BS_TARGET_AR)",
        "TARGET_CC": "$(DX_BS_TARGET_CC)",
        "TARGET_CXX": "$(DX_BS_TARGET_CXX)",
    },
    build_script_toolchains = ["@rules_dx//rust:build_script_cc_env"],
    crate = "*",
)
```

- `dx init` writes this annotation with every `cargo.from_cargo` hub it writes.

## Patched dependencies

- A consumer resolves from the Bazel Central Registry only. No version is named `<upstream version>.dx.<n>`.
- Each patch is upstream and then in the Bazel Central Registry, or rules_dx code or an extension.
- A patch is a `single_version_override` in the root `MODULE.bazel`. Bazel ignores an override in a non-root module, so `dx generate` copies each patch and override into the consumer's root module.
- `rules_py` is pinned in the test harness until its release is in the Bazel Central Registry.

## Root module

- No `register_toolchains` or `register_execution_platforms` call is `dev_dependency`. A test that needs another toolchain selects it with a transition.
- A repo that only a `dev_dependency` usage brings in is named only under `tests/`, `tools/` and `examples/`. No `<lang>/tests/consumer/` names one.
- A `dev_dependency` tag never supplies a version, url, `sha256`, SDK part or target platform that a language rule needs.

## Defaults

- Every toolchain and SDK has a default version in `<lang>/pins.json`, with its urls and `sha256`.
- The extension that declares a toolchain or SDK declares the default repos when no module sets a tag. Bazel fetches a repo only when a build needs it.
- A consumer writes a tag only to pick another pinned version. A consumer never writes a `sha256`.
- An SDK with optional parts declares one repo per part. A rule attribute picks the parts. No tag lists parts.
- rules_dx registers every toolchain of every platform in the manifest `platforms`, cross targets included.
- rules_dx registers its SDK toolchains ahead of an upstream default, and patches an upstream that names a fixed repo.

## Licenses

- A license is the only setup a user must decide.
- One extension accepts licenses: `dx_licenses` in `core/extensions.bzl`, with the tag `accept(ids = [...], terms_sha256 = {...})`. `terms_sha256` is optional; an id it pins at a hash that differs from the terms in `core/licenses/pins.json` fails with the tag to re-accept. Only root-module tags count.
- No other extension, rule attribute or environment variable accepts a license.
- The manifest `setup.licenses` lists the ids a language needs and the platforms that need them.
- `dx init --accept-license <id>` writes the tag.
- When the detected languages need an id that is neither given nor in `MODULE.bazel`, `dx init` exits non-zero, names the id and the flag, and writes nothing.
- A fetch that needs an id that is not accepted fails and names the id.

## Flags

- No language needs a flag to build with its default toolchain. A flag only picks another registered toolchain or a mode.
- A rule that chooses what to build for takes `platforms` and applies a transition. No consumer sets `--platforms`, a minimum OS flag or an SDK version flag.
- A flag Bazel can take only from an rc file is in the manifest `setup.flags`. dx writes it into `.dx/bazelrc/` when the workspace has that language's files.
- The `.bazelrc` that `dx init` writes holds the `try-import` lines of `.dx/bazelrc/`. It holds no other flag.
- Root `.bazelrc` gets language flags from the same generated layers. It sets no other build flag.

## Platform families

What a consumer writes beyond its sources:

| Family | `MODULE.bazel` | Per target |
| --- | --- | --- |
| Apple | `apple-xcode-license` | `bundle_id`, signing attributes |
| Android | `android-sdk-license` | `app_id`, signing attributes |
| CUDA | `cuda-eula` | `gpu_archs` |
| Qt | nothing | `modules` |
| MSIX | `windows-sdk-buildtools` | identity and signing attributes |
| C and C++ with MSVC | `visual-studio-build-tools` | nothing |
| Every other language | nothing | nothing |

- An app macro declares its own provisioning target. One call builds one app.

## Manifest

- `setup` is a field of `<lang>/lang.json`. Its keys are `licenses`, `flags`, `hubs` and `cc_toolchains`.
- `cc_toolchains` is true for a language whose rules need a C or C++ toolchain. When the workspace has a detected language and none sets it, `.dx/bazelrc/` turns off the rules_dx C and C++ toolchains and Bazel's host detection on Linux and macOS.
- `hubs` holds the ecosystem entries that `locks.md` fixes.
- `dx init` reads `setup`. No Rust file repeats an extension label, a tag name or a rule-set version.

## Docs

- The README quickstart is: get the `dx` release binary, run `dx init --apply`. It shows no file to create.
- A generated language page shows the consumer `MODULE.bazel` of its fixture.
- No user page shows an override, a `sha256` or a toolchain registration.

## Tests

- Every language with `entry_points` has `<lang>/tests/consumer/`: the smallest sources that build one target and run one test, with no third-party package.
- The directory holds the sources and the files `dx init --apply` writes for them: `BUILD.bazel`, and `MODULE.bazel` stored as `consumer.MODULE.bazel`.
- Its `BUILD.bazel` is a package of the main module and loads `@rules_dx//<lang>:defs.bzl`. Its targets are in-graph fixtures in the default set.
- One unit test per language copies the sources under `TEST_TMPDIR`, runs `dx init --apply` with a fake Bazel and the Gazelle binary from runfiles, and compares every written file with the checked-in one.
- One unit test reads the `MODULE.bazel` snapshot and fails on an override, a `dev_dependency` toolchain registration, or a dev-only repo named outside the allowed directories.
- It fails when a `consumer.MODULE.bazel` holds anything but `module`, the `rules_dx` `bazel_dep` and license tags.
- These tests start no Bazel server.
- `tools/testing/consumer/pending.txt` lists the languages with no passing fixture. It only shrinks.
- `//deploy/private/release/tests:quickstart_consumer_test` is the one nested proof of module resolution. It runs the README `dx init` line with `--no-generate`, adds the overrides `tools/testing/consumer/pending.txt` lists, pins the dx and launcher it built through `dx_prebuilt`, and runs `tools/dx` as `bazel run @rules_dx//dx/launch:dx --`. `//examples/adopt-polyglot:consumer_test` covers `dx generate`.
