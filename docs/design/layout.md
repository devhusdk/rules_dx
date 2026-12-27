# Layout design

This page fixes the repository layout.

## Modules

- The repo is one Bazel module, `rules_dx`. Users add one `bazel_dep`.
- Language rule sets are `bazel_dep`s of `rules_dx` at their `# floor:` versions. Bazel fetches a rule set only when a loaded `.bzl` file needs it.
- dx loads a language's quality aspects only when the workspace has that language's files.
- The PHP, Lua and Qt rules live in `php/`, `lua/` and `qt/`, like every other language. Once rules_dx 0.1.0 is in the Bazel Central Registry they move to the rule-set modules `rules_php`, `rules_lua` and `rules_qt`. The rules for rule-set modules on the design pages apply from that move.
- rules_dx owns the rule-set modules. It depends on each like any upstream rule set, and each depends back as a normal `bazel_dep`.
- A rule-set module holds the build rules: toolchain, `<lang>_library`, `<lang>_binary`, `<lang>_test`, `<lang>_bench`, providers, runtime pins and the dependency hub. Its public API is `@rules_<lang>//<lang>:defs.bzl` and `@rules_<lang>//<lang>:extensions.bzl`.
- After the move, `<lang>/` in rules_dx keeps the dx layer: `lang.json`, quality, coverage, docs, Gazelle and CLI ecosystem code; `<lang>/private/defs.bzl` wraps the rule-set macros.
- `NativeRuntimeInfo`, `native_runtime` and every `consumer_archive` wrapper stay in rules_dx `deploy/`. A rule-set module ships no runtime metadata; `deploy/` wraps its outputs.
- rules_dx's floor on each rule-set module is `equals tested` and moves with each rules_dx release.
- There are no family modules. A family is a grouping label in the language manifest, used for CI sharding and docs.

## Language directory

Each language owns one top-level directory. `language-skeleton.md` fixes its shape.

```text
<lang>/defs.bzl          public rules and macros
<lang>/extensions.bzl    public module extensions
<lang>/BUILD.bazel       toolchain_type and public config flags
<lang>/lang.json         manifest
<lang>/pins.json         tool pins
<lang>/README.md         guide
<lang>/private/          rules, toolchains, aspects, quality, coverage, tools
<lang>/tests/            tests
```

- A module extension is named after its language (`qt`, `ocaml`), or after its sub-feature if it serves one (`cuda_license`, `zig_deps`).
- `defs.bzl` is the only file users load. `private/` holds everything else.
- `cc`, `go`, `haskell` and `zig` each keep a `private/bench/bench_run.rs` with only their output parser, and Rust keeps its parser in `rust/private/tools/bench_report`. `cli/bench_run` holds the shared runner and the `dx-bench/v1` envelope writer, so every OS gets the same native runner.
- `tests/` holds the language tests, fixtures, Starlark suites and `testdata/`.
- `<lang>/tests/consumer/`, and every directory named `repo`, is a Bazel workspace of its own. The root `REPO.bazel` ignores both by pattern, so no package of the root module lives in a directory with such a name.

## Labels

- Rules and macros: `@rules_dx//<lang>:defs.bzl`.
- Toolchain type: `@rules_dx//<lang>:toolchain_type`.
- No label points into `private/`.

## Executable macro signatures

This rule covers every public `<lang>_binary`, `<lang>_test`, `<lang>_bench` and `<lang>_fuzz_test` macro in `<lang>/private/defs.bzl`.

```text
<lang>_<kind>(name, *, srcs = None, main = None, <other parameters>, **kwargs)
```

- `name` is the only positional parameter; the rest are keyword-only.
- `srcs` is the first keyword parameter of a macro that takes it.
- `srcs` defaults to `None` in binary and test macros. A bench or fuzz macro may require it.
- `main` names the entry file, follows `srcs` and defaults to `None`.
- No macro takes `entry_point`. JVM macros take `main_class` or `target_class`.

## Shared directories

```text
core/       shared Starlark
config/     public build settings
cli/        the dx CLI
dx/         only a BUILD.bazel, with the targets dx runs in a consumer workspace
deploy/     publishing rules
gazelle/    shared Gazelle plugins
ci/         CI templates consumers include by URL
tools/      maintainer-only scripts and generators
patches/    upstream patches
platforms/  platform names, flags and hub
toolchains/ toolchain packages generated from lang.json files
e2e/        the consumer workspace CI tests against this checkout, and the BCR presubmit module
docs/       user docs
examples/   tested examples
```

- `core/` holds providers, the quality framework, `dx_wrap` and the toolchain and pins factory, and no language code.
- `e2e/` keeps no `.dx` or `third_party/rules_dx`: the CI job writes them with this checkout's dx, and the release candidate generates them into the source archive for the BCR presubmit.
- `ci/` holds one directory per CI system.
- `patches/` holds upstream patches. The header of each patch names its upstream and gives its reason.
- The release archive leaves out the maintainer directories, the root's own `.bcr` and `.dx`, and every package with a test directory in its path: `fixtures`, `testdata`, `tests`, or a name that ends in `_test` or `fixture`. So a shipped package loads no `.bzl` file of a package that is left out, and only its `testonly` and `corpus` targets name one. A test helper that shipped packages load lives in `core/testing/` or `tools/testing/`.
- Every `Cargo.toml` ships, because Cargo reads the manifest of each workspace member in the consumer's build.
- The root holds only language directories with a `lang.json` and the directories above.
- Every `.bzl` file is loaded, every fixture and Rust file is named by a target or a test, every `filegroup` and exported file has a user, and every directory belongs to a package.

## Quality code

- `core/quality/` holds the framework: runner, adapters, shipped configs, the tool table and the aspect factory.
- A language's aspects, tool rows and tool packages live in `<lang>/private/quality/`.
- A file family with no rules, such as Markdown, CSS or YAML, gets no root directory. Its aspects and tool rows stay in `core/quality/families/`.
- `core/quality/core_aspects.json` lists those families' aspects, and the core docs aspect, in the shape of the `lang.json` `quality` and `docs` entries. A family that no linter covers says why in `no_linter`. Its `attr_aspects` entry names the attributes the quality bundle aspects and dx check follow, such as `crate`. Its `inert` entry names the rule kinds and rule files the bundle aspects skip; dx check leaves such targets out of the quality build when a pattern expands to them. The bundle aspects visit a rules_dx rule only when its `.bzl` file is `<name>/private/defs.bzl` of a `lang.json` directory or is listed under `carriers`; `languages_without_defs` names the languages that have no such file. `//tools/testing:quality_carriers_test` reads the rule files and fails, on every host, for a file whose rule owns quality sources or compile actions a check replays but is not listed, and for a listed file that does not exist. It does not read the test packages that `//:module_srcs` leaves out. For those, the quality build inside rules_dx fails and names the target and the list. A consumer's quality build has no such check, because a consumer cannot edit the list.
- A shard that checks files outside its runtime's languages, such as Prettier's, lives in `core/quality/families/` and loads no language `.bzl` file. Any other shard lives with the language that owns its runtime: `js` in `javascript/`, `jvm` in `java/`, `beam` in `erlang/`, `dotnet` in `dotnet/`, `cc` in `cc/`.
- A tool has all its rows in one `_tools.bzl` table.
- A `<name>_tools.bzl` file is data and loads only core data files `//core/quality:tool_defs.bzl` and `//core/quality:taxonomy.bzl`.
- A config package `core/quality/configs/<tool>/` holds one `config.<ext>` and loads only core `.bzl` files.
- A tool shipped as a prebuilt binary or bundle has no runtime owner. Its package stays in `core/quality/tools/`.

## Node tools

- `javascript/` owns the package and launcher of every tool that runs on Node.
- There is one tool hub, `@dx_npm_tools`. Its `package.json`, `pnpm-lock.yaml` and launcher live in `javascript/private/quality/`.
- No other directory holds a tool `package.json`, a tool lockfile or a second `npm_translate_lock` for tools.
- Every Node tool has one target in `javascript/private/quality/bin/`.
- `javascript/private/quality/js.bzl` defines the aspects of the JavaScript family: one shard per Node tool, plus the `js` shard for `tsc`. It loads the shared ones from `core/quality/families/web.bzl`. A check resolves only the Node tools its targets run.
- `javascript/private/quality/js_tools.bzl` holds the rows of Biome, ESLint, remark, Stylelint and `tsc`. The rows of the other Node tools are in `core/quality/families/core_tools.bzl`.
- `javascript/private/quality/tsc.bzl` holds the `tsc` aspect. It loads no TypeScript rules, so a check of JavaScript fetches none. `typescript/private/quality/` holds the gate and the report over it.
- Another directory uses a hub tool through `//javascript/private/quality/bin:<tool>` as an attribute default and copies no entry point.

## Language manifest

`<lang>/lang.json` is the single description of a language.

- `core/modules/lang.schema.json` fixes its fields. A test validates every manifest against it.
- Every platform the rules support is in `platforms` or in `unsupported`, which maps it to the reason. A gap with no established reason says `unknown`. Tool rows and the support matrix read the reason from here and never repeat it.
- A rule or a part of a language that runs on fewer platforms than its language has a row in `limits`, with its title, the platforms it runs on and the reason. The build error, the support matrix and `dx status` read the row. A row about a flag or a file of the user, not about the platform, has no `platforms`, and only the build error shows it. `compat_cases` and `unsupported` in `core/cells.bzl` take the name of the language or the row, so `dx` prints the reason when you ask for such a target.
- Each reason in `unsupported` has a row in `evidence`, and each `limits` row with `platforms` has its own `evidence`. It is one of three:
  - `upstream`: no release of the package from `version` on has a file whose name contains one of the `platform` marks.
  - `ours`: the open issue that would lift the limit. Use it when the limit is our choice or our gap.
  - `vendor`: a link to a page of the vendor that shows the limit.

  The `switched-off` workflow looks up the packages and the issues, and fails when a limit may be over. Nothing looks up a `vendor` link.
- It drives quality registration, the dx ecosystem registry, `dx init`, the support matrix and the per-language docs.
- Its `quality` entry names the aspect file and, in `capabilities`, what it checks: `format`, `lint` or `typecheck`. The aspect of a capability is `real_<family>_<capability>_aspect`; `quality.aspects` lists the aspects of a capability with other names. dx loads the file when the workspace has a file with an extension in `file_extensions` or a name in `file_names` alone or before a dot.
- `quality.classes` lists the file classes of its quality taxonomy row, keyed by `quality.family` or else by `name`. Without it, the one class is that key. An empty list means no row.
- `quality.source_edges` maps an attribute to the rule kinds that compile the sources of the target it names, such as `crate` of `rust_test`. A check of one file follows them to those rules.
- `rule_files` lists the `.bzl` files of other modules whose rules belong to the language. dx reads the language of a target from the file that defines its rule; a rule from `<lang>/` of rules_dx needs no entry.
- `shared_rule_files` lists rule files that belong to another language. A rule from one also counts for this language when its `srcs` has a file with an extension in `file_extensions`, such as a `js_library` with a `.vue` file. A language whose docs aspect accepts rules of other modules must fill one of the two lists.
- `docs.aspects` defaults to `real_<name>_docs_aspect`.
- A tool runs by default for every class in its `tool()` row. To keep it off, its support row names the tool it collides with in `collides_with`, or the open problem in `off`.
- `core/modules/lang_data.bzl` fills in the defaults. A manifest writes only the exceptions.
- The `dx_langs` extension reads the `lang.json` of every top-level directory that has one. Starlark gets them from `@dx_langs//:langs.bzl`, and the generators from `@dx_langs//:languages.json`.
- Its `commands` entry maps a tool name to the `@rules_dx` label a dx command runs for the language.
- `cli/families/languages.json` is generated at build time from the `quality`, `docs`, `setup` and `commands` entries, with `core/quality/core_aspects.json` as its `core` section, and read by the dx plan registry.

## Tool pins

`<lang>/pins.json` holds the pinned tools.

- Each pin records the `sha256` and the urls.
- One shared `core/` extension reads every `pins.json`.
- `dx update` rewrites the files. Nobody edits them by hand.
- The manifest `pins` field names the language's pin files.
- A rule-set module reads its own `pins.json` with its own extension, and `dx update` rewrites it in that module's repo.
