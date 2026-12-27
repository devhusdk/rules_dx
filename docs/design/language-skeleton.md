# Language skeleton design

This page fixes the shape of every language directory. A language directory is a root directory with a `lang.json`. Platform and packaging directories such as `android` and `msix` are language directories. `docs/design/layout.md` fixes the repository around them.

## Membership

- A language directory exports at least one rule or macro from `defs.bzl`, or one module extension from `extensions.bzl`.
- A directory that exports neither is not a root directory. Its quality code follows the quality rules in `docs/design/layout.md`. Its tests move to the language that owns the rules they test.
- A runtime shared by several languages is a language directory. Those languages load it from `//<runtime>/private`.

## Entries

- `docs/design/layout.md` lists the entries of a language directory.
- `defs.bzl` and `extensions.bzl` hold the public API, and `repositories.bzl` public repository rules.
- A language has at most one pin file. The manifest `pins` field is `["pins.json"]` or empty.
- A repository `BUILD` template is `<lang>/private/<repo>.BUILD.bazel`.
- A public platform, constraint value or flag is a target in `<lang>/BUILD.bazel`. No public package sits below it.
- Language code lives under `<lang>/`, not in `core/quality/tools/<lang>` or `tools/coverage/<lang>`.
- No target in a `<lang>/private/` `BUILD.bazel` file has `//visibility:public`, a `tools/visibility` package group whose `packages` include `public`, or a `tools/visibility/visibility.bzl` constant that names either.
- Every `.bzl` file that is not public API calls `visibility()` after its loads and names only the packages that load it. `//tools/api:bzl_visibility_test` fails on one that does not; the public files are those directly in a top-level package with a name from `_PUBLIC_NAMES` in `tools/api/public_bzl_repo.bzl`.

## Private directories

These names are reserved inside `<lang>/private/` for code with that role.

| Name         | Holds                                         |
| ------------ | --------------------------------------------- |
| `toolchain/` | toolchain rules, repository rules and the hub |
| `quality/`   | aspects, tool rows and tool packages          |
| `coverage/`  | coverage collectors and reports               |
| `bench/`     | the bench harness                             |
| `fuzz/`      | the fuzz harness                              |
| `ide/`       | editor integration                            |
| `tools/`     | tool programs                                 |
| `platforms/` | private platforms and constraint values       |

- `private/` holds no directory named `toolchains`, `tests`, `testing`, `testdata` or `fixtures`, except `private/tools/<tool>/testdata/`.
- `<lang>/private/defs.bzl` defines the public macros.

## Public names

- `defs.bzl` holds a docstring, `load` statements and `name = _name` assignments and defines nothing.
- `defs.bzl` exports only rules, macros and providers: no constant, no helper function.
- Rule and macro names start with `<lang>_`.
- A rule that builds another language's sources is named `<lang>_<other>_<kind>`. `<other>` is a language directory name.
- A rule with a common role uses its suffix: `library`, `binary`, `test`, `bench` or `fuzz_test`.
- A provider name ends in `Info`. Lower-cased, it starts with the directory name without underscores.
- A module extension that creates the language toolchain is named `<lang>`. Any other extension name starts with `<lang>_` or is an ecosystem id from the manifest.
- The entry points of a language are the rules and macros its `<lang>/*.bzl` files export, without the `extensions.bzl` and `repositories.bzl` files. The language page and the supported surface page read them from there.
- The manifest `title` is the display name and differs from `name`.

## Executable macros

- Every executable rule (`<lang>_binary`, `<lang>_test`, `<lang>_bench`, `<lang>_fuzz_test`) is a macro that calls `dx_wrap_binary` or `dx_wrap_test` from `//core:wrapper.bzl`.
- A language whose runner is not an upstream rule passes its own rule as `upstream_rule`.

## Platforms

- A public rule or macro that builds for a platform other than the command-line platform takes `platforms`.
- `platforms` is a string list of platform labels. Unset or empty means the command-line platform.
- No other parameter selects a target platform. `platform`, `target_platform`, `cells`, `os` and `arch` are not parameter names.
- The rule applies the transition in `core/platform.bzl`. No file under `<lang>/private/` names `//command_line_option:platforms`.
- A language that builds for the WebAssembly platforms sets `wasm = True` in its `dx_language_spec`. For every other language, `core/platform.bzl` fails a target that lists one.
- `target_compatible_with` only marks compatibility. A macro derives it from the manifest `platforms` field through `@dx_langs//:langs.bzl`.
- The manifest `platforms` field lists host and CI cells. A target-OS list, such as the one in `swift/private/platforms/support.bzl` or `flutter/private/platforms.bzl`, is outside this rule and not derived from the manifest.

## Toolchains

- A language that defines its own toolchain declares `//<lang>:toolchain_type`.
- The manifest `toolchains` field describes the `toolchain()` targets. `dx run //core/modules:update_lang_projections` writes them to `toolchains/<lang>/BUILD.bazel`, so Bazel picks a toolchain without fetching a repository.
- A `toolchain()` that the field cannot describe stands in `<lang>/private/toolchain`, or in a template that a `dx_toolchains.package` tag adds to `@dx_toolchains`. An extension writes `toolchain()` targets to a hub of its own only when consumer tags or an upstream table decide which targets exist, not what they hold.
- A language that uses an upstream rule set's toolchain registers the upstream repository instead.
- `MODULE.bazel` registers whole packages, such as `//toolchains/<lang>:all`. Bazel registers the targets of a package in name order, so where order matters the names carry it.
- Only `dx_pins` in `//core:extensions.bzl` uses `pins.json`, through one `dx_pins.pin` tag per file in `MODULE.bazel`. It loads the checked-in `//core:pins_data.bzl` instead of reading the files, so it records no file input. The `dx_quality_*` data is in `//core:quality_pins_data.bzl`, whose `quality_data()` decodes it on each call, so only its text stays in the memory of the Bazel server. `dx update` regenerates these files when it bumps a pin. After editing a `pins.json` or a `dx_pins` tag by hand, run `dx run //core/modules:update_pins_data`.
- A `dx_pins.pin` tag with `build` declares one repository per platform. When the `<lang>` extension declares the repositories, the tag leaves `build` out and the extension reads the pins from `//core:pins_data.bzl`.
- Every `use_extension` on a rules_dx label names `//<dir>:extensions.bzl`.
- Every toolchain and SDK a public rule resolves is declared without `dev_dependency`. A consumer adds no `register_toolchains` line.
- The `<lang>` extension declares the default repos when no module sets a tag. Its consumer tag only picks another pinned version.
- An SDK under a license is declared for every consumer. Only `dx_licenses` in `//core:extensions.bzl` accepts it. An unaccepted fetch fails and names the id.
- A `dev_dependency` usage of a language extension calls only tags that declare a development hub or test dependencies.

## Tests

- `<lang>/tests/BUILD.bazel` declares the language tests.
- Starlark suites are `<lang>/tests/<subject>_tests.bzl`. Rule and macro analysis tests go in `defs_tests.bzl`, expected analysis failures in `failure_tests.bzl`, pin and hub checks in `toolchain_tests.bzl`.
- A unit test of a private tool program sits in that program's package; no other test sits in `private/`.
- A suite loads private symbols through the package visibility of `//<lang>/private`. `defs.bzl` exports nothing for tests.
- A language with executable macros calls `dx_wrapper_contract_tests` from `//core:conformance.bzl` in `tests/BUILD.bazel`.
- A language defines no copy of the shared test macros in `core/` and `tools/testing/`.

## Fixtures

- `<lang>/tests/conformance/` holds the conformance fixtures of `docs/design/tests.md`: the smallest targets of the language.
- `<lang>/tests/consumer/` holds the consumer fixture of `docs/design/consumer-setup.md`.
- Every other fixture lives in `<lang>/tests/fixtures/<name>/`. `<name>` is lower-case with underscores.
- A fixture that is a workspace of its own lives in `tests/fixtures/<name>/repo/`.
- The path of every fixture directory appears in a `BUILD.bazel`, `.bzl` or `MODULE.bazel` file outside that fixture.
- `examples/` holds only workspaces that span several languages. A one-language example is a fixture.

## README

- `docs/languages/<lang>.md` is generated from `Install`, `Rules` and the README sections.
- `<lang>/README.md` is the hand-written guide. Its first line is `# <title>`.
- Its `##` headings come from this ordered list: `Dependencies`, `Generate`, `Quality`, `Coverage`, `Bench and fuzz`, `API docs`, `Packaging`, `Toolchain`, `Platforms`, `License`.
- Any other topic is a `###` heading under one of them.
- It has no `Install`, `Start` or `Rules` section.

## New language

A new language takes these steps only.

1. Run `dx run //tools/new_language -- <lang>` and fill in `<lang>/lang.json`. Delete `pins.json` or `extensions.bzl` if the language needs none.
2. Add `<lang>/tests/conformance/BUILD.bazel`, and `<lang>/tests/consumer/` when `defs.bzl` exports a rule or macro.
3. Add the `dx_pins.pin`, `use_extension` and `register_toolchains` lines to `MODULE.bazel`.
4. Run the generators.
