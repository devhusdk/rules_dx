# Config Reference

Use this page to see which config file each tool reads and to set up the `dx` tags in `MODULE.bazel`, `security.toml` and `license.toml`.

`security.toml` and `license.toml` are optional and live in the workspace root, beside `MODULE.bazel`. An unknown key fails the run. Dates are `YYYY-MM-DD`. In an `[[exception]]` or `[[inventory]]` entry, keys whose default is `none` are required, except `texts.member` and `texts.text_sha256`. A [`security.toml` exception](#securitytoml-exception) instead takes one of two sets.

## Root files

When your repo uses ruff, biome, eslint or vale, dx writes a root config that extends the shipped one, so plain tools and your editor apply the same rules as `dx check`:

```toml
# Made by dx, ignored by git. Edit it to make it yours, then run dx and commit it.
extend = ".cache/dx/config/ruff/base.toml"
```

To change a rule, edit the file (say `line-length = 120`) and run any dx command. dx says it is now yours; commit it, `.gitignore` and `.dx/bazelrc`, which lists your config files. Delete the file to go back.

- With a config of your own, such as `.ruff.toml`, `biome.jsonc` or `_vale.ini`, dx writes none.
- To turn off a vale rule, add `Dx.Markers = NO` below `[*]`. Setting `StylesPath` for your own styles or `Packages` drops the shipped rules; copy those you want from `.cache/dx/config/vale/styles`.
- dx warns about vale configs named `.vale` or `_vale` and ESLint configs it can't read (`eslint.config.ts`, `.eslintrc.json`). Move their rules to `.vale.ini` or `eslint.config.mjs`.
- To add an ESLint plugin, add it to `package.json`, update `pnpm-lock.yaml`, run `dx generate` and import it. The shipped config's own packages keep dx's versions.
- After a fresh clone, run dx once so plain tools find the config.
- `dx check` doesn't take the Python version from `requires-python`; set `target-version` in `ruff.toml` to match plain ruff.
- Services that never run dx, such as review bots, can't read a file that extends `.cache/dx/config/`.

For the other tools, your root file replaces the shipped config, so a rule you leave out has the tool's default. Commit it with `.dx/bazelrc`. The [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files) lists the file names dx reads; the first one wins. The table also says which tools read a [config in a subfolder](#config-in-a-subfolder).

### RuboCop config

`.rubocop.yml` (or `.config/.rubocop.yml`, `.config/rubocop/config.yml`) replaces the shipped config. To build on it:

```yaml
inherit_from: .cache/dx/config/rubocop/base.yml

Metrics/ParameterLists:
  Max: 8
```

Plain paths inside the repo only in `inherit_from` and `require` (which start with `./`): no globs, URLs, anchors or ERB. Set `TargetRubyVersion` under `AllCops`. For extra gems such as `rubocop-rails`, [use your own lock's `rubocop`](https://github.com/devhusdk/rules_dx/blob/main/ruby/README.md#formatting-and-linting). Plain `rubocop` needs the shipped config's gems in your `Gemfile`.

### PHPStan config

`phpstan.neon` (or its `.dist` and dotted variants) replaces the shipped config. To build on it:

```yaml
includes:
  - .cache/dx/config/phpstan/base.neon
  - phpstan-baseline.neon

parameters:
  checkMissingCallableSignature: false
```

- With the shipped rules, set no `level` and don't include `phpstan-strict-rules` or `phpstan-deprecation-rules`, or errors double. You can include those two from `vendor/phpstan/` without the shipped rules; nothing else in `vendor/` is allowed, and no extension loads by itself.
- Use plain repo paths in `includes`, `bootstrapFiles`, `scanFiles` and `stubFiles`; list files in `scanFiles`, as `scanDirectories` is not read.
- For bleeding edge rules, include `phar://phpstan.phar/conf/bleedingEdge.neon`.
- `excludePaths` applies; what gets checked comes from `BUILD.bazel`, not `paths`.

### detekt config

`config/detekt/detekt.yml` or `detekt.yml` replaces the shipped config. Start with `dx config override detekt`. Only rules you make active run. Keep `XmlOutputReport` on. dx has no detekt plugins, so remove sections such as `formatting` or accept them:

```yaml
config:
  excludes: "formatting,Compose"
```

Findings in `detekt-baseline.xml` or `config/detekt/baseline.xml` are hidden either way.

### Stylelint suppressions

A root `stylelint-suppressions.json` hides the errors it lists. Write it with `npx stylelint "**/*.css" --suppress`. It holds a count per rule and file; going over shows all of them. Warnings still show, and stale entries don't fail.

### ESLint suppressions

A root `eslint-suppressions.json` works the same way. Write it with `npx eslint . --suppress-all`.

### ansible-lint config

A root `.ansible-lint` (or `.yml`, `.yaml`, `.config/ansible-lint.yml`) replaces the shipped config. Start with `dx config override ansible_lint`. Findings in `.ansible-lint-ignore` are hidden; with `strict: true`, only entries ending in `skip`. `exclude_paths` and `write_list` have no effect; remove files from the target instead.

### Redocly config

A `redocly.yaml` replaces the shipped config for its folder and below. Start with `dx config override redocly`. `extends` takes only built-in rulesets, and `plugins` and `resolve` fail. `.redocly.lint-ignore.yaml` applies only next to your own `redocly.yaml`.

### actionlint config

`.github/actionlint.yaml` or `.yml` lists your runner labels and ignored messages:

```yaml
self-hosted-runner:
  labels:
    - gpu-box
paths:
  .github/workflows/nightly.yml:
    ignore:
      - label "beta-box" is unknown
```

Write it yourself, then run `dx sync` and commit `.dx/bazelrc` with it. Paths start at the workspace root, and `ignore` entries are regexes. Unknown keys are skipped silently.

### Configs you copy

Some tools read one file that can't extend another, such as `.hadolint.yaml`. Start from the shipped one with `dx config override hadolint`. Notes per tool, where dx differs from the plain tool:

- `cfn_lint`: only keys that pick regions or rules, such as `regions` and `ignore_checks`.
- `clang_tidy`: set `Checks`; `InheritParentConfig` fails, so copy the checks you need from the other config; `HeaderFilterRegex` has no effect.
- `credo`: no `requires` or `plugins`; `included` has no effect; only the first of `.credo.exs` and `config/.credo.exs` is read.
- `fortitude`: set `force-exclude = true` for `exclude` to count; settings in `pyproject.toml` or `fpm.toml` must move to `.fortitude.toml`.
- `fsharplint`: only the rules in your file run.
- `elvis`: the file starts with `config`; `files` patterns start at the workspace root; a group that matches no file of a target is skipped.
- `julialint`: paths start at the workspace root; unknown keys or rules fail.
- `luals`: `workspace.library` must be a workspace folder or `${3rd}/`, with a dep on it; `runtime.plugin` fails; dx sets `checkThirdParty` and `libraryFiles`.
- `perlcritic`: select at least one policy.
- `phpcs`: rule refs must be in the repo, so Composer standards don't work; `<autoload>`, `bootstrap`, `filter` and `installed_paths` fail; `<file>` and `basepath` have no effect.
- `psscriptanalyzer`: a settings file without formatting rules means no formatting.
- `qmllint`: also read by `dx typecheck`.
- `scalafix`: only built-in rules; `include`, remote or `file:` rules and empty `rules` fail.
- `selene`: library files go next to `selene.toml` or in the workspace root, and the one next to it wins; for `roblox`, commit `roblox.yml`; `exclude` has no effect.
- `swift_format` and `swift_lint` share one file; copy it with `dx config override swift_format`.
- `swiftlint`: `included` and `excluded` have no effect; rules that need SourceKit fail or don't run.
- `tflint`: only built-in Terraform rules; no `plugin` rulesets; a `varfile` must be in the target's `srcs`.
- `ty`: settings go in `ty.toml`, not `pyproject.toml`; imports resolve through `deps`; remove `python` and `typeshed`; keep the shipped `[[overrides]]` to allow any import in notebooks.
- `hadolint` and `perlcritic`: dx still demands digests, ignore reasons and fatal warnings.

To give a tool a second config, for example for your editor, use a [`dx_tool_config`](quality-tools.md#tool-config-files).

### Configs of csharpier, latexindent and prettier

Your own `.csharpierrc` or `.prettierrc` replaces the shipped config of `dx format` for its folder and below. Start with `dx config override csharpier` or `dx config override prettier`. `latexindent` reads a root `localSettings.yaml`, which you write yourself. Then run `dx sync` and commit `.dx/bazelrc`.

`prettier` JavaScript configs, the `package.json` key and `.prettierignore` are not read. `plugins` may only name `prettier-plugin-astro`, `-svelte`, `-gherkin`, `-sh`, `@prettier/plugin-xml`, `@prettier/plugin-php` and `prettier-plugin-tailwindcss`, which dx loads at its own versions. The Tailwind plugin runs only when you name it.

### Config for one target

List a [`dx_tool_config`](quality-tools.md#tool-config-files) in a target's `aspect_hints` to give that target its own config. A tool that lints and formats with one config, such as `ruff` or `biome`, uses it for both.

A tool that only formats and works in a subfolder, such as `clang_format` or `stylua`, has no config per target: `aspect_hints cannot bind a config of the formatter 'stylua'`. Put the file in the folder of the sources under the name the tool looks for, such as `.clang-format`, or tag the target `no-format`. A config set with `--@rules_dx//config:config_<tool>` replaces the files in folders too, so remove that flag first.

### Config in a subfolder

For the tools with `yes` under "Works in a subfolder" in the [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files), a config in `sub/` replaces the root file for the files in `sub/` and below. The nearest config above a file wins, also when one target has files from several folders. A config [for one target](#config-for-one-target) still comes first. `clang_tidy` checks a header with the config of the source that includes it; a header checked on its own uses the config closest to it.

For `csharpier`, `docstrfmt`, `fortitude`, `prettier`, `stylelint` and `taplo`, path patterns start at the config's folder; for `typos`, `yamlfmt` and `yamllint`, at the workspace root. A `lychee` `exclude_path` matches anywhere in the full path: write `sub/old/`, not `^sub/old/`.

After you add or remove one, run `dx sync` and commit `.dx/bazelrc` with it. Until then `dx check` fails.

A config replaces the one above it, so copy the rules you want to keep. A `.sqlfluff` keeps the settings of your `.sqlfluff` files above it, as in plain SQLFluff. A `.clang-format` with `BasedOnStyle: InheritParentConfig` keeps the settings of the one above it. For ruff and biome, extend the root file instead:

```toml
extend = "../ruff.toml"
line-length = 80
```

`sub/biome.json` needs `"root": false`, or `dx check` and biome fail:

```json
{
  "root": false,
  "extends": ["../biome.json"]
}
```

ESLint uses only the nearest config, so import the root one:

```js
import root from "../eslint.config.mjs";

export default [...root, { rules: { "no-console": "error" } }];
```

For yamllint, write the path from the workspace root. Of your own configs, it can name the root one or one in a folder above:

```yaml
extends: app/.yamllint
```

Clippy uses one config per crate, the nearest to its root source file. Clippy tests use the root `clippy.toml`. Name biome files `biome.json` or `biome.jsonc`, without a leading dot. Vale reads only the root `.vale.ini`. `[tool.ruff]` in `pyproject.toml` is not read; move it to `ruff.toml`.

## `dx config`

Copies a tool's shipped config so you can edit it, and shows what you changed. [`dx status --all`](status.md) lists the config file each tool reads.

```sh
dx config override ruff
dx config diff ruff
```

```text
dx config diff <tool> | override <tool> [--output text|json]
```

`<tool>` is a tool id such as `ruff` or `hlint`. The [global flags](README.md) work too.

| Form                        | What it does                                                                                                                          |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `dx config diff <tool>`     | Unified diff from the base to your root file.                                                                                         |
| `dx config override <tool>` | Copies the base to the root file, usually with a `dx: override of base <sha>` header. It replaces a file dx made, never one of yours. |

`override` also fails for unused tools, tools whose root config dx doesn't read (such as `tsc`) and `vale` (edit `.vale.ini`).

### Output

`override` prints the file it wrote. `diff` prints the diff. With `--output json`, there is a `config_file` event with `tool`, `path`, `role` (`root`), `base`, `edited` and, for `diff`, `patch`. A failure is one `error` with code `config_failed`. Reports: none.

### Exit codes

| Code | Meaning                                                                                                                                      |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                                                     |
| `1`  | `override` over your own root file, a missing base, or invalid `dx` tags in `MODULE.bazel`.                                                  |
| `2`  | Usage error: a missing or extra word, an unknown tool, `diff` with no root file, or `override` for a tool whose root config dx doesn't read. |
| `36` | dx could not run git or read a file.                                                                                                         |

## MODULE.bazel

The settings of the workspace and the tools of each language. dx and plain `bazel` both read them:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.settings(
    coverage_min = 80,
    skip_tools = ["typos"],
)
dx.tools(language = "rust", lint = ["clippy"])
dx.tools(
    language = "go",
    format = [],
    lint = [],
    typecheck = [],
)
```

Every environment variable and tag attribute is also listed under [Settings](https://devhusdk.github.io/rules_dx/docs/settings.html).

Without tags, every language found runs its default tools. Only the root module's tags count, including `include()`d files. Write plain calls with literal values; unknown names fail with file and line.

### dx.settings

Write it at most once.

| Attribute                    | Type            | Default | Meaning                                                                                                                      |
| ---------------------------- | --------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `allowed_large_files`        | list of strings | `[]`    | Paths the [build output check](check.md#build-output-check) accepts; a trailing `/` covers a folder. Lock files always pass. |
| `cache_key_header`           | string          | none    | HTTP header carrying the [remote cache](../../remote-cache.md) key, such as `"x-buildbuddy-api-key"`. Unset sends no key.    |
| `commits`                    | string          | off     | `"conventional"` makes `dx check` report [commit subjects](check.md#commit-messages) that are not conventional commits.      |
| `coverage_min`               | integer         | `0`     | Lowest line coverage percent; `0` is no minimum. See [Coverage minimums](coverage.md#coverage-minimums).                     |
| `coverage_min_changed_lines` | integer         | `0`     | The same for the lines you added.                                                                                            |
| `generate_targets`           | list of strings | `[]`    | [Targets `dx generate --apply` runs](generate.md#your-own-generated-files), in order, as `//package:name`.                   |
| `skip_tools`                 | list of strings | `[]`    | Tools dropped from every language.                                                                                           |

### dx.tools

One tag per language. A list you leave out keeps the [default tools](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools); a language with no defaults is unchecked until you add one.

| Attribute   | Type            | Default       | Meaning                                                    |
| ----------- | --------------- | ------------- | ---------------------------------------------------------- |
| `language`  | string          | required      | The language or file type, such as `"python"` or `"toml"`. |
| `lint`      | list of strings | default tools | Tools that lint it.                                        |
| `format`    | list of strings | default tools | Tools that format it.                                      |
| `typecheck` | list of strings | default tools | Tools that typecheck it.                                   |

A plain list replaces the defaults (`lint = ["clippy"]`). A list of only `+` and `-` entries edits them (`lint = ["-pydoclint", "-typos"]`); don't mix the two. `[]` runs none. An unsupported tool fails with the choices:

```text
MODULE.bazel:9: language `yaml` has no `format` tool `yamllint`; choose from `yamlfmt`
```

## Leave out a folder

Write this in the folder's `BUILD.bazel`:

```starlark
# dx:exclude
```

dx then leaves out every target there and below. `dx security` and `dx license` still check package lists that `MODULE.bazel` uses, and the whole folder when [passed as a scope](audit.md#scopes). The line, like any other `# dx:` word, is an error in the root `BUILD.bazel`.

## security.toml

The policy for [`dx security`](audit.md), merged over the dx base. `versions` uses the range syntax of the dependency set's ecosystem.

### security.toml top level

| Key                | Type             | Default        | Meaning                                                                                                                            |
| ------------------ | ---------------- | -------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `exception`        | array of tables  | none           | Accepted advisories and non-registry packages.                                                                                     |
| `fail_on`          | array of strings | all five kinds | Advisory kinds that fail: `vulnerability`, `unsound`, `unmaintained`, `notice`, `yanked`. Others are `info`. Replaces the default. |
| `registry_mirrors` | array of strings | `[]`           | Registries that only mirror the public one. See [Registry mirrors](audit.md#registry-mirrors).                                     |

### security.toml `[[exception]]`

| Key        | Type   | Default | Meaning                                                                               |
| ---------- | ------ | ------- | ------------------------------------------------------------------------------------- |
| `advisory` | string | none    | Advisory id, such as `GHSA-aaaa-bbbb-cccc`.                                           |
| `package`  | string | none    | Package the advisory hits, or the package you accept.                                 |
| `set`      | string | none    | Dependency set that owns the package.                                                 |
| `path`     | string | none    | Label pattern of `oci_deploy` targets whose image scan finds it, such as `//app/...`. |
| `scanner`  | string | none    | `oci`, `trivy_config` or `trivy_image_config`.                                        |
| `versions` | string | none    | Affected version range.                                                               |
| `source`   | string | none    | Where a non-registry package comes from, as `dx security` prints it.                  |
| `revision` | string | none    | Its locked commit, hash or version, as printed. Omit only when the message has none.  |
| `reason`   | string | none    | Why you accept the risk.                                                              |
| `expires`  | string | none    | Date the exception ends.                                                              |

An entry accepts either:

- an advisory: `advisory`, `versions` and exactly one of `set`, `path` or `scanner`;
- a [non-registry package](audit.md#packages-outside-a-registry): `set`, `source` and maybe `revision`.

With `scanner = "oci"`, `package` is the image package and `versions` is `*` or a range. With `trivy_config` or `trivy_image_config`, `advisory` is the trivy ID (such as `DS-0002`), `package` is a workspace-relative file (for images, its `BUILD.bazel`) or `*`, and `versions` is `*`.

## license.toml

The policy for [`dx license`](audit.md), merged over the dx base. A list you set replaces the base's.

### license.toml top level

| Key            | Type            | Default | Meaning                       |
| -------------- | --------------- | ------- | ----------------------------- |
| `policy`       | table           | empty   | License tiers.                |
| `distribution` | table           | empty   | Which scopes are internal.    |
| `exception`    | array of tables | none    | Accepted license findings.    |
| `inventory`    | array of tables | none    | Licenses you declare by hand. |

### license.toml `[policy]`

| Key           | Type             | Default     | Meaning                            |
| ------------- | ---------------- | ----------- | ---------------------------------- |
| `blocked`     | array of strings | the dx base | License ids that fail every scope. |
| `distributed` | table            | empty       | Tiers for distributed scopes.      |
| `families`    | table of tables  | empty       | Tiers per family, such as `npm`.   |

### license.toml `[policy.distributed]`

| Key      | Type             | Default     | Meaning                       |
| -------- | ---------------- | ----------- | ----------------------------- |
| `allow`  | array of strings | the dx base | License ids that pass.        |
| `review` | array of strings | `[]`        | License ids that need review. |
| `deny`   | array of strings | the dx base | License ids that fail.        |

### license.toml `[policy.families.<family>]`

| Key      | Type             | Default | Meaning                                    |
| -------- | ---------------- | ------- | ------------------------------------------ |
| `review` | array of strings | `[]`    | Extra ids that need review in this family. |

### license.toml `[distribution]`

| Key        | Type             | Default | Meaning                             |
| ---------- | ---------------- | ------- | ----------------------------------- |
| `internal` | array of strings | `[]`    | Label patterns for internal scopes. |

### license.toml `[[exception]]`

| Key        | Type   | Default | Meaning                                         |
| ---------- | ------ | ------- | ----------------------------------------------- |
| `package`  | string | none    | Package the finding names.                      |
| `family`   | string | none    | Family of the package, such as `npm` or `ruby`. |
| `license`  | string | none    | Exact license string of the finding.            |
| `versions` | string | none    | Affected version range.                         |
| `reason`   | string | none    | Why you accept the license.                     |
| `expires`  | string | none    | Date the exception ends.                        |

### license.toml `[[inventory]]`

| Key                     | Type        | Default | Meaning                                                                                                              |
| ----------------------- | ----------- | ------- | -------------------------------------------------------------------------------------------------------------------- |
| `package`               | string      | none    | Package the entry covers.                                                                                            |
| `family`                | string      | none    | Family of the package.                                                                                               |
| `license`               | string      | none    | License id of the package.                                                                                           |
| `versions`              | string      | none    | Version range the entry covers.                                                                                      |
| `text_present`          | boolean     | `false` | The license text ships with the package.                                                                             |
| `copyright`             | string list | `[]`    | Copyright lines printed before `texts`. Needs `texts`.                                                               |
| `texts`                 | table list  | `[]`    | `{ url = "https://...", sha256 = "<hex>" }`. Implies `text_present`. Used in NOTICE for cargo crates without a text. |
| `texts.member`          | string      | none    | Path inside the archive at `url`. Needs `texts.text_sha256`.                                                         |
| `texts.text_sha256`     | string      | none    | SHA-256 of the text at `member`; `sha256` is then the archive's.                                                     |
| `texts.redistributable` | boolean     | `true`  | `false` records that the text may not be copied.                                                                     |
