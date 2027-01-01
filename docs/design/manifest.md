# Language manifest design

This page fixes the two data files of a language directory: the manifest and the tool pins.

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
- Its `quality` entry names the `.bzl` file with its checks in `bzl`, the default tools of `format`, `lint` and `typecheck` in `defaults`, and the files of the language. A file belongs to the language when its extension is in `file_extensions`, or when a name in `file_names` is its whole name or the part before the first dot.
- `quality.classes` lists the file classes of its quality taxonomy row, keyed by `quality.family` or else by `name`. Without it, the one class is that key. An empty list means no row.
- `quality.source_edges` maps an attribute to the rule kinds that compile the sources of the target it names, such as `crate` of `rust_test`. A check of one file follows them to those rules.
- `rule_files` lists the `.bzl` files of other modules whose rules belong to the language. dx reads the language of a target from the file that defines its rule; a rule from `<lang>/` of rules_dx needs no entry.
- `shared_rule_files` lists rule files that belong to another language. A rule from one also counts for this language when its `srcs` has a file with an extension in `file_extensions`, such as a `js_library` with a `.vue` file. A language whose docs aspect accepts rules of other modules must fill one of the two lists.
- `docs.aspects` defaults to `real_<name>_docs_aspect`.
- A tool runs by default for every class in its `tool()` row. To keep it off, its support row names the tool it collides with in `collides_with`, or the open problem in `off`.
- `core/modules/lang_data.bzl` fills in the defaults. A manifest writes only the exceptions.
- The `dx_langs` extension reads the `lang.json` of every top-level directory that has one. Starlark gets them from `@dx_langs//:langs.bzl`, and the generators from `@dx_langs//:languages.json`.
- `warnings` tells dx how the compiler names a warning that fails the build. Each row lists the Bazel `actions` it reads, by the start of their names, and the `signs` in their output. A match for `errors` means that dx can't tell whether the warning failed the build, so it says nothing. `flags` maps a pattern to the value for `attribute` that turns the warning off, and `attributes` picks another attribute by the name of the compiled file. `advice` is what dx says when a warning has no flag, which it knows by counting the matches of `warning`. A row with `rules` counts only for rule kinds that start with it, or when dx does not know the rule kind.
- `allow_warnings` is the setting that lets all warnings of a target pass: the `attribute` and its `value`. `rule_attributes` lists the rules that take the value in another attribute. The value is a list of flags, `false`, or the `rule` and `attributes` of a target that the attribute must name.
- `test_layout` is the one phrase that says where a test of the language goes and how it is named.
- Its `commands` entry maps a tool name to the `@rules_dx` label a dx command runs for the language.
- `cli/families/languages.json` is generated at build time from the `quality`, `docs`, `setup`, `commands`, `test_layout`, `allow_warnings` and `warnings` entries, with `core/quality/core_aspects.json` as its `core` section, and read by the dx plan registry.

## Tool pins

`<lang>/pins.json` holds the pinned tools.

- Each pin records the `sha256` and the urls.
- One shared `core/` extension reads every `pins.json`.
- `dx update` rewrites the files. Nobody edits them by hand.
- The manifest `pins` field names the language's pin files.
- A rule-set module reads its own `pins.json` with its own extension, and `dx update` rewrites it in that module's repo.
