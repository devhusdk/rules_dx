# Config Reference

Use this page to see which config file each tool reads and to set up the `dx` tags in `MODULE.bazel`, `security.toml` and `license.toml`.

`security.toml` and `license.toml` live in the workspace root, the directory that holds `MODULE.bazel`. Both are optional. An unknown key fails the run. Dates are `YYYY-MM-DD`. In an `[[exception]]` or `[[inventory]]` entry, every key whose default is `none` is required. The one difference is an [`[[exception]]` in `security.toml`](#securitytoml-exception), which takes one of two sets of keys.

## Root files

When a language in the repo uses ruff, biome, eslint or vale, dx writes a config for it in the workspace root. The file extends the config rules_dx ships, so the plain tools and your editor use the same rules as `dx check`:

```toml
# Made by dx, ignored by git. Edit it to make it yours, then run dx and commit it.
extend = ".cache/dx/config/ruff/base.toml"
```

To change a rule, edit the file. For example, add `line-length = 120`. Then run any dx command, such as `dx check`. dx tells you that the file is now yours:

```text
dx: ruff.toml: you changed this, so it is now yours. Commit ruff.toml and .gitignore.
```

Commit `.dx/bazelrc` too. It lists your config files, so Bazel uses the same ones on every machine.

- To go back, delete the file and run dx.
- When you already have a config for the tool, such as `.ruff.toml`, `biome.jsonc` or `_vale.ini`, dx writes none.
- To turn off a shipped vale rule, add it to `.vale.ini`, such as `Dx.Markers = NO` below `[*]`. To add your own styles, or `Packages`, set `StylesPath` to a folder in your repo. The shipped rules then no longer apply. Copy the ones you want to keep from `.cache/dx/config/vale/styles`.
- dx warns about a vale config named `.vale` or `_vale`, and writes none next to it. Move its rules to `.vale.ini`.
- dx warns about an ESLint config that `dx check` cannot read, such as `eslint.config.ts` or `.eslintrc.json`, and writes none next to it. Move its rules to `eslint.config.mjs`.
- `dx sync` installs the plugins of the shipped ESLint config in `.cache/dx/config/eslint/node_modules`. To add a plugin to your own config, add it to `package.json`, update `pnpm-lock.yaml`, run `dx generate` and import it by name. `dx check` then runs it at the version in your lockfile. For the packages that the shipped config imports, `dx check` always uses its own versions.
- After a fresh clone, run dx once so that plain tools and your editor find the config. Bazel needs no dx run.
- Plain ruff and your editor take the Python version from `requires-python` in `pyproject.toml`. `dx check` does not. Set `target-version` in `ruff.toml` to use one version everywhere.
- A service that never runs dx, such as a review bot, cannot read a committed file that extends `.cache/dx/config/`.

### RuboCop config

When your repo has a `.rubocop.yml`, `dx check` uses it instead of the config rules_dx ships. To start from the shipped rules and change some, inherit them:

```yaml
inherit_from: .cache/dx/config/rubocop/base.yml

Metrics/ParameterLists:
  Max: 8
```

Then run `dx check` and commit `.dx/bazelrc` with the config.

- dx also finds `.config/.rubocop.yml` and `.config/rubocop/config.yml`. It uses the first of the three, and none in a subfolder.
- Your `.rubocop_todo.yml` counts when `inherit_from` names it.
- Write plain paths inside the repo in `inherit_from`. `dx check` fails on a glob, a URL, a YAML anchor or ERB there. The same goes for your own Ruby files in `require`, which start with `./`.
- Set `TargetRubyVersion` below `AllCops`. `dx check` does not take the version from `.ruby-version` or `Gemfile.lock`.
- `dx check` skips the files that `Exclude` below `AllCops` lists.
- When your config needs another gem, such as `rubocop-rails`, [use the `rubocop` of your own lock](https://github.com/devhusdk/rules_dx/blob/main/ruby/README.md#formatting-and-linting).
- Plain `rubocop` needs the gems of the shipped config in your `Gemfile` when you inherit it.

### PHPStan config

When your repo has a `phpstan.neon`, `dx check` uses it instead of the config rules_dx ships. To start from the shipped rules and change some, include them:

```yaml
includes:
  - .cache/dx/config/phpstan/base.neon
  - phpstan-baseline.neon

parameters:
  checkMissingCallableSignature: false
```

Then run `dx check` and commit `.dx/bazelrc` with the config.

- Set no `level` when you include the shipped rules, and do not include the two extensions below. PHPStan would run each shared rule twice, so errors double and a baseline no longer fits. Without the shipped rules, set a `level`.
- dx uses the first of `.phpstan.neon`, `phpstan.neon`, `.phpstan.neon.dist`, `phpstan.neon.dist`, `.phpstan.dist.neon` and `phpstan.dist.neon`, and none in a subfolder.
- A baseline, `.neon` or `.php`, counts when `includes` names it.
- From a `.php` file in `includes`, `dx check` also takes each `.neon` or `.neon.dist` file that the file names as a whole quoted string, such as `__DIR__ . '/phpstan-baseline.neon'`.
- Write plain paths inside the repo in `includes`, `bootstrapFiles`, `scanFiles` and `stubFiles`. `dx check` fails on a parameter such as `%rootDir%` there. It does not read `scanDirectories`: list the files in `scanFiles`.
- You can include the rules of `phpstan-strict-rules` and `phpstan-deprecation-rules` from `vendor/phpstan/`. `dx check` uses its own copy of both, and fails on any other file in `vendor/`. It loads no extension on its own, also when you use `phpstan/extension-installer`.
- For the bleeding edge rules, include `phar://phpstan.phar/conf/bleedingEdge.neon`.
- `dx check` skips the files that `excludePaths` lists. The targets to check come from your `BUILD.bazel` files, not from `paths`.

### detekt config

When your repo has a `config/detekt/detekt.yml` or a `detekt.yml`, `dx check` uses it instead of the config rules_dx ships. To start from a copy of the shipped rules, run:

```shell
dx config override detekt
```

Then run `dx check` and commit `.dx/bazelrc` with the config.

- detekt cannot extend a config, and `dx check` does not add detekt's own defaults to yours. Only the rules you make active run.
- When both files exist, dx uses `config/detekt/detekt.yml`. It uses none in a subfolder.
- The detekt of dx has no plugins, so it refuses a section such as `formatting` or `Compose`. Remove the section, or tell detekt to accept it:

  ```yaml
  config:
    excludes: "formatting,Compose"
  ```

- Leave detekt's `XmlOutputReport` on. `dx check` reads that report, and fails without it.
- `dx check` hides the findings that your baseline lists, with or without your own config. It uses the first of `detekt-baseline.xml` and `config/detekt/baseline.xml`.

### Stylelint suppressions

When your repo has a `stylelint-suppressions.json` in the root, `dx check` hides the errors that it lists, with or without your own Stylelint config. To write the file with your own Stylelint, run:

```shell
npx stylelint "**/*.css" --suppress
```

Then run `dx check`.

- The file holds a count for each rule in each file. When a file has more errors of a rule than its count, `dx check` shows all of them.
- An entry that is no longer needed does not fail `dx check`.
- Stylelint suppresses errors only. A rule that your config gives the severity `warning` still shows.
- dx reads no `stylelint-suppressions.json` in a subfolder.

### ESLint suppressions

When your repo has an `eslint-suppressions.json` in the root, `dx check` hides the errors that it lists, with or without your own ESLint config. To write the file with your own ESLint, run:

```shell
npx eslint . --suppress-all
```

Then run `dx check`.

- The file holds a count for each rule in each file. When a file has more errors of a rule than its count, `dx check` shows all of them.
- An entry that is no longer needed does not fail `dx check`.
- ESLint suppresses errors only. A rule that your config sets to `warn` still shows.
- dx reads no `eslint-suppressions.json` in a subfolder.

### ansible-lint config

When your repo has an ansible-lint config in the root, such as `.ansible-lint`, `dx check` uses it instead of the config rules_dx ships. To start from a copy of the shipped rules, run:

```shell
dx config override ansible_lint
```

Then run `dx check` and commit `.dx/bazelrc` with the config.

- dx uses the first of `.ansible-lint`, `.ansible-lint.yml`, `.ansible-lint.yaml`, `.config/ansible-lint.yml` and `.config/ansible-lint.yaml`, and none in a subfolder.
- `dx check` hides the findings that your ignore file lists, with or without your own config. It uses the first of `.ansible-lint-ignore` and `.config/ansible-lint-ignore.txt`.
- When your config sets `strict: true`, only the ignore entries that end in `skip` hide a finding.
- `exclude_paths` does not take out a file that a target lists, because dx gives ansible-lint each file by name. Remove the file from the target.
- `write_list` has no effect. dx chooses the fixes itself.

### Redocly config

When your repo has a `redocly.yaml` in the root, `dx check` uses it instead of the config rules_dx ships. To start from a copy of the shipped rules, run:

```shell
dx config override redocly
```

Then run `dx check` and commit `.dx/bazelrc` with the config.

- `extends` can name only the rulesets that Redocly has built in, such as `recommended`. `dx check` fails on a path or a URL there, and on the keys `plugins` and `resolve`.
- `dx check` hides the findings that a `.redocly.lint-ignore.yaml` in the root lists, but only when you have your own `redocly.yaml`. Redocly looks for the file next to its config.

### actionlint config

When your repo has a `.github/actionlint.yaml`, or a `.github/actionlint.yml`, `dx check` uses it for your GitHub workflows. If you have both, dx reads the `.yaml` file, as actionlint does. Use it to list the labels of your own runners, or to ignore messages in some workflows:

```yaml
self-hosted-runner:
  labels:
    - gpu-box
paths:
  .github/workflows/nightly.yml:
    ignore:
      - label "beta-box" is unknown
```

Run `dx sync` after you add the file, and commit `.dx/bazelrc` with it.

- Paths in `paths` start at the workspace root. Each `ignore` entry is a regular expression that matches the message.
- `dx check` fails when actionlint can't read the file. actionlint skips a key it does not know, so check the spelling of a key that has no effect.
- `dx config override` does not work for actionlint. Write the file yourself.

### Configs you copy

Some tools read one config file that cannot extend another, such as `hadolint` and its `.hadolint.yaml`. When your repo has that file in the root, `dx check` uses it instead of the config rules_dx ships. To start from a copy of the shipped rules, run:

```shell
dx config override hadolint
```

Then run `dx check` and commit `.dx/bazelrc` with the config. The [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files) lists the files that dx reads for each tool. When you have more than one of them, dx uses the first.

- Your file replaces the shipped one, so a rule you leave out is off or has the default of the tool. dx reads none of these files in a subfolder.
- `cfn_lint`: use only keys that pick regions or rules, such as `regions` and `ignore_checks`. `dx check` fails on any other key, such as `templates`, and lists the keys you can use.
- `perlcritic`: select at least one policy. The tool fails when your profile selects none.
- `swift_format` and `swift_lint` share one file. Copy it with `dx config override swift_format`, which also has the layout settings.
- `julialint`: paths in `exclude`, `include` and `[[override]]` start at the workspace root. `dx check` fails on an unknown key or rule.
- `fsharplint`: only the rules in your file run.
- `qmllint`: a category you leave out has the default of qmllint. `dx typecheck` reads the same file.
- `ty`: dx passes the import paths of each target itself, so a module in `root` or `extra-paths` is found only when a target in `deps` has it. Remove `python` and `typeshed` from `[environment]`: `dx typecheck` fails on a folder it does not have.
- `ty`: dx does not read `[tool.ty]` in `pyproject.toml`. Move it to `ty.toml`.
- `ty`: the shipped config accepts any import in a notebook. Keep its `[[overrides]]` section if you want that.
- `fortitude`: a file that `dx check` names is checked even when `exclude` lists it. Set `force-exclude = true` to leave it out.
- `fortitude`: dx does not read `[tool.fortitude]` in `pyproject.toml` or `[extra.fortitude]` in `fpm.toml`. Move it to `.fortitude.toml`.
- `tflint`: dx has only the Terraform rules that tflint contains. `dx lint` fails on a `plugin` block for another ruleset, such as `aws`, on `version` or `source` in `plugin "terraform"`, and on `varfile`. dx lints each module folder on its own, so `call_module_type` has no effect.
- `luals`: `workspace.library` can name a folder in your workspace or one below `${3rd}/`. A file in that folder is found only when a target in `deps` has it. `dx typecheck` fails on any other path, such as `$VIMRUNTIME`, and on `runtime.plugin`. If your editor needs one, give dx a second config through a [`dx_tool_config`](quality-tools.md#tool-config-files).
- `luals`: dx sets `workspace.checkThirdParty` and `diagnostics.libraryFiles` itself.
- `clang_tidy`: set `Checks`. clang-tidy has no checks of its own when you leave it out, and `dx lint` fails when none is on. `dx lint` also fails on `InheritParentConfig: true`, because dx reads no config above the workspace root.
- `clang_tidy`: `HeaderFilterRegex` has no effect. dx reports findings only in the file it checks, not in the headers that file includes.
- `scalafix`: dx has only the rules that scalafix contains. `dx lint` fails on an `include`, on a rule that starts with `file:`, `github:`, `https:` or `dependency:`, and when `rules` is empty.
- `credo`: `checks: %{enabled: [...]}` replaces the list of checks, and `checks: [...]` changes the default list of Credo. `dx lint` fails on `requires` and `plugins`, because dx has only the checks that Credo contains.
- `credo`: `included` has no effect, because dx checks the files of each target. dx does not check a file that `excluded` matches. The plain tool merges `.credo.exs` and `config/.credo.exs`, and dx reads only the first one.
- `phpcs`: a `<rule ref>` can name a ruleset, a sniff or a folder in your repo. A path that starts with a dot starts at the folder of its ruleset, any other path at the workspace root. `dx lint` fails on a path that is not in your repo, such as one below `vendor`, and on `<autoload>`, `bootstrap`, `filter` and `installed_paths`. So a standard from Composer does not work.
- `phpcs`: `<file>` and `basepath` have no effect. dx checks the files of each target.
- `selene`: `std` and the `base` of a library can name files in your repo, such as `std/acme.yml` for `std = "lua54+std/acme"`. All of them start at the workspace root. `dx lint` fails on a library that is neither in your repo nor built in. For `roblox`, run `selene generate-roblox-std` and commit `roblox.yml`.
- `selene`: a lint you leave out has the default level of selene. `exclude` has no effect, because dx checks the files of each target.
- `swiftlint`: `child_config`, `parent_config` and `baseline` can name files in your repo. `dx lint` fails on a URL or a file that is missing, which the plain tool can ignore.
- `swiftlint`: `included` and `excluded` have no effect. dx checks the files of each target. The default rule `statement_position` does not run, because it needs SourceKit. `dx lint` fails when you turn on another rule that needs it, such as `indentation_width`.
- `hadolint`: `dx check` still asks for a digest on each base image and a reason in each ignore comment.
- `perlcritic`: `dx check` still asks for `use warnings FATAL => 'all'` and a reason in each `## no critic`.

### Configs of csharpier, latexindent and prettier

When your repo has a config for one of these formatters in the root, such as `.csharpierrc`, `localSettings.yaml` or `.prettierrc`, `dx format` uses it instead of the config rules_dx ships. Run `dx sync` after you add the file, and commit `.dx/bazelrc` with it. The [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files) lists the files that dx reads for each tool. When you have more than one of them, dx uses the first.

- Your file replaces the shipped one, so an option you leave out has the default of the tool. dx reads none of these files in a subfolder.
- `dx config override` does not work for these tools. Write the file yourself.
- `latexindent`: the plain tool reads these files only with `-l`, and then merges all of them. `dx format` reads the first one only.
- `prettier`: dx does not read a JavaScript or TypeScript config, the `prettier` key in `package.json`, or `.prettierignore`.
- `prettier`: `plugins` can name `prettier-plugin-astro`, `prettier-plugin-svelte`, `prettier-plugin-gherkin`, `prettier-plugin-sh`, `@prettier/plugin-xml` and `@prettier/plugin-php`. dx uses its own version of each, and loads it for its file types also when you do not name it. `dx format` fails on any other npm package there. If your editor needs one, give dx a second config without it through a [`dx_tool_config`](quality-tools.md#tool-config-files).

### Config in a subfolder

`sub/ruff.toml`, `sub/biome.json` or `sub/clippy.toml` applies to the files below `sub/`, in dx, Bazel, plain tools and your editor. It replaces the root file there. dx never changes it. For clippy, dx leaves out tests: they use the root `clippy.toml`, while `cargo clippy` uses the one in `sub/` for them too. A `clippy.toml` cannot extend another file, so copy the root rules you want to keep. For ruff and biome, extend the root file to start from its rules. In `sub/ruff.toml`:

```toml
extend = "../ruff.toml"
line-length = 80
```

In `sub/biome.json`, set `"root": false`. Without it, `dx check` and biome fail for the files below `sub/`:

```json
{
  "root": false,
  "extends": ["../biome.json"]
}
```

ESLint uses only the nearest config. In `sub/eslint.config.mjs`, import the root file:

```js
import root from "../eslint.config.mjs";

export default [...root, { rules: { "no-console": "error" } }];
```

`dx check` also needs `"root": false` in a subfolder that `files.includes` of the root `biome.json` leaves out, though plain biome skips that folder.

Vale reads one config per run, the one in the workspace root. dx does not read a `.vale.ini` in a subfolder.

Biome does not read `.biome.json` or `.biome.jsonc` in a subfolder. Name the file `biome.json` or `biome.jsonc`.

dx does not read `[tool.ruff]` in `pyproject.toml`, and warns when it finds one. Move it to a `ruff.toml` in the same folder.

## `dx config`

Lists the config file each tool reads and the base dx writes for it under `.cache/dx/config/`.

```sh
dx config
dx config ruff
dx config override ruff
dx config diff ruff
dx config --output json
```

```text
dx config [<tool> | diff <tool> | override <tool>] [--output text|json]
```

`<tool>` is a tool id, such as `ruff` or `hlint`. A tool's root file is its config file in the workspace root, such as `ruff.toml`. The base is the file dx renders for it, such as `.cache/dx/config/ruff/base.toml`.

### Forms

| Form                        | What it does                                                                                                                                                                                                                                                                |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dx config`                 | Prints one line per tool your workspace uses.                                                                                                                                                                                                                               |
| `dx config <tool>`          | Prints every file the tool reads, in order: the root file when there is one, then the base. Works for any tool with a base.                                                                                                                                                 |
| `dx config diff <tool>`     | Prints a unified diff from the base to the root file. The `dx: override of base` header line is ignored. Prints nothing when the copy is unchanged.                                                                                                                         |
| `dx config override <tool>` | Copies the base to the tool's root file and adds a `dx: override of base <sha>` comment on top. `<sha>` is the git blob sha of the base. The copy for some tools, such as `buildifier`, gets no header, so `dx upgrade` leaves it alone. This is the only form that writes. |

The copy does not refer to the base, so an editor plugin with its own tool binary reads it without dx. `dx config override <tool>` replaces a root file dx made. It refuses when the root file is yours. Remove it first. It also fails for a tool your workspace does not use, for a tool whose root config dx does not read, such as `tsc`, and for `vale`. Edit `.vale.ini` instead.

### Output

`dx config` prints one line per tool:

```text
ruff  ruff.toml  override of .cache/dx/config/ruff/base.toml  edited
taplo  -  dx base .cache/dx/config/taplo/base.toml
```

| Column    | Meaning                                                                                                  |
| --------- | -------------------------------------------------------------------------------------------------------- |
| Tool      | The tool id.                                                                                             |
| Root file | The root file, or `-` when the workspace has none.                                                       |
| Relation  | `override of <base>`: the root file replaces the base. `dx base <base>`: the tool reads the base itself. |
| `edited`  | Shown when the root file starts with a `dx: override of base <sha>` comment.                             |

With `--output json`, dx prints `command_started`, one `config_file` event per file, then `command_finished`. Each `config_file` event has:

| Field    | Meaning                                                                            |
| -------- | ---------------------------------------------------------------------------------- |
| `tool`   | The tool id.                                                                       |
| `path`   | The file path.                                                                     |
| `role`   | `root` or `base`.                                                                  |
| `base`   | The relation, such as `override of .cache/dx/config/ruff/base.toml`, or `dx base`. |
| `edited` | `true` when the root file has the override comment.                                |
| `patch`  | `dx config diff` only: the unified diff as one string, empty when unchanged.       |

- `dx config` emits each tool's root file, or its base when the tool has no root file.
- `dx config <tool>` emits every file the tool reads.
- `dx config diff <tool>` emits the root file with `patch`.
- `dx config override <tool>` emits the root file it wrote.

A failure emits one `error` with code `config_failed`.

Reports: none.

### Flags

| Flag                             | What it does                               |
| -------------------------------- | ------------------------------------------ |
| `-o, --output text\|json`        | Choose the output format. Default `text`.  |
| `--workspace <dir>`              | Run in this workspace.                     |
| `-q, --quiet`                    | Hide summaries.                            |
| `-v, --verbose`                  | Show more logs.                            |
| `--color auto\|always\|never`    | Set color output.                          |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

Scopes: none. `dx config` takes a tool name, not scopes.

### Exit codes

| Code | Meaning                                                                                                                                                            |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `0`  | Success.                                                                                                                                                           |
| `1`  | `override` when the root file is yours, a missing base file, or `dx` tags in `MODULE.bazel` that are not valid.                                                    |
| `2`  | Usage error: an unknown tool, `diff` on a tool with no root file, `override` for a tool whose root config dx does not read, a missing tool name, or an extra word. |
| `36` | dx could not run git or read a file.                                                                                                                               |

## MODULE.bazel

Holds the settings of the workspace and the tools of each language. dx and plain `bazel` both read these tags:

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

Without a tag, every language found in the tree runs its default tools with the shipped config.

- Only the tags of the root module count, also those in a file it includes with `include()`.
- Write each tag as a plain call with literal values. dx rejects a tag in a list comprehension or with a computed value.
- An unknown name or a value that is not allowed fails the run with the file and line of the tag.

### dx.settings

Settings of the whole workspace. Write it at most once.

| Attribute                    | Type            | Default | Meaning                                                                                                                                               |
| ---------------------------- | --------------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `allowed_large_files`        | list of strings | `[]`    | Paths the [build output check](check.md#build-output-check) accepts. An entry that ends in `/` covers a folder. Lock files are always accepted.       |
| `cache_key_header`           | string          | none    | The HTTP header that carries the key of the [remote cache](../../remote-cache.md), such as `"x-buildbuddy-api-key"`. Left out, dx sends no key.       |
| `commits`                    | string          | off     | `"conventional"` makes `dx check` report each [commit subject](check.md#commit-messages) that is not a conventional commit.                           |
| `coverage_min`               | integer         | `0`     | Lowest percent, 0 to 100, of lines your tests must reach. `0` sets no minimum. See [Coverage minimums](coverage.md#coverage-minimums).                |
| `coverage_min_changed_lines` | integer         | `0`     | Lowest percent, 0 to 100, of the lines you added that your tests must reach. `0` sets no minimum.                                                     |
| `generate_targets`           | list of strings | `[]`    | Targets `dx generate --apply` runs, in this order, written as `//package:name`. See [Your own generated files](generate.md#your-own-generated-files). |
| `skip_tools`                 | list of strings | `[]`    | Tools dropped from every language, such as `["typos"]`.                                                                                               |

### dx.tools

The tools of one language. Write at most one tag per language. A list you leave out keeps the default tools. [Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists them. A language that is not listed there has none, so nothing checks it until you add its tag.

| Attribute   | Type            | Default       | Meaning                                                    |
| ----------- | --------------- | ------------- | ---------------------------------------------------------- |
| `language`  | string          | required      | The language or file type, such as `"python"` or `"toml"`. |
| `lint`      | list of strings | default tools | Tools that lint the language.                              |
| `format`    | list of strings | default tools | Tools that format the language.                            |
| `typecheck` | list of strings | default tools | Tools that typecheck the language.                         |

A plain list replaces the default tools: `lint = ["clippy"]`. A list whose entries all start with `+` or `-` edits the default tools instead, so tools added to the defaults later still reach you: `lint = ["-pydoclint", "-typos"]`. Mixing the two forms fails the run.

An empty list runs no tool: `format = []`. To turn a language off, set all three lists to `[]`.

Each language supports its own tools for each list. Any other tool fails the run, and the error lists the ones you can use:

```text
MODULE.bazel:9: language `yaml` has no `format` tool `yamllint`; choose from `yamlfmt`
```

A tool that does not run on your platform is still a valid choice.

## Leave out a folder

Write this line in the `BUILD.bazel` file of the folder:

```starlark
# dx:exclude
```

dx then leaves out every target in that folder and below it. `dx security` and `dx license` still check the package lists there that `MODULE.bazel` uses, and check the whole folder when you [pass it as a scope](audit.md#scopes). The line is an error in the `BUILD.bazel` file of the workspace root, and so is any other line that starts with `# dx:` and a word.

## security.toml

Sets the policy for `dx security`. dx merges this file over the dx base. The commands are in [`dx security` and `dx license`](audit.md).

`versions` uses the version range syntax of the dependency set's ecosystem.

### security.toml top level

| Key                | Type             | Default        | Meaning                                                                                                                                                                     |
| ------------------ | ---------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `exception`        | array of tables  | none           | Accepted advisories, and accepted packages from outside a registry.                                                                                                         |
| `fail_on`          | array of strings | all five kinds | Advisory kinds that fail the run: `vulnerability`, `unsound`, `unmaintained`, `notice`, `yanked`. Other kinds are reported as `info`. A list set here replaces the default. |
| `registry_mirrors` | array of strings | `[]`           | URLs of registries that only mirror the public one. See [Registry mirrors](audit.md#registry-mirrors).                                                                      |

### security.toml `[[exception]]`

| Key        | Type   | Default | Meaning                                                                                                                |
| ---------- | ------ | ------- | ---------------------------------------------------------------------------------------------------------------------- |
| `advisory` | string | none    | Advisory id, such as `GHSA-aaaa-bbbb-cccc`.                                                                            |
| `package`  | string | none    | Package the advisory hits, or the package you accept.                                                                  |
| `set`      | string | none    | Dependency set that owns the package.                                                                                  |
| `path`     | string | none    | Label pattern of the `oci_deploy` targets whose image scan finds the package, such as `//app/...`.                     |
| `scanner`  | string | none    | Scanner that reports the finding: `oci`, `trivy_config` or `trivy_image_config`.                                       |
| `versions` | string | none    | Affected version range.                                                                                                |
| `source`   | string | none    | Where a package from outside a registry comes from, as the message of `dx security` prints it.                         |
| `revision` | string | none    | Locked commit, hash or version of that package, as the message prints it. Leave it out only when the message has none. |
| `reason`   | string | none    | Why you accept the risk.                                                                                               |
| `expires`  | string | none    | Date the exception ends.                                                                                               |

An entry accepts one of two things:

- An advisory: set `advisory`, `versions` and exactly one of `set`, `path` and `scanner`.
- A [package from outside a registry](audit.md#packages-outside-a-registry), such as a Git dependency: set `set`, `source` and maybe `revision`.

The scanners:

- `scanner = "oci"` covers a finding from the image scan of every `oci_deploy` target. `package` is the image package. `versions` is `*` or a range that holds the installed version.
- `scanner = "trivy_config"` covers a `trivy_config` lint finding. `advisory` is the trivy ID, such as `DS-0002`. `package` is the workspace-relative file, or `*` for every file. `versions` must be `*`. `dx lint` drops covered findings until `expires`.
- `scanner = "trivy_image_config"` covers a `trivy_image_config` lint finding. `package` is the workspace-relative `BUILD.bazel` of the image, or `*`. The other fields work as for `trivy_config`.

## license.toml

Sets the policy for `dx license`. dx merges this file over the dx base. The commands are in [`dx security` and `dx license`](audit.md).

A list you set here replaces the dx base's list. A list you leave out comes from the dx base. The dx base's `review` lists are empty.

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

| Key                     | Type        | Default | Meaning                                                                                                                                                                           |
| ----------------------- | ----------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `package`               | string      | none    | Package the entry covers.                                                                                                                                                         |
| `family`                | string      | none    | Family of the package, such as `npm` or `ruby`.                                                                                                                                   |
| `license`               | string      | none    | License id of the package.                                                                                                                                                        |
| `versions`              | string      | none    | Version range the entry covers.                                                                                                                                                   |
| `text_present`          | boolean     | `false` | The license text ships with the package.                                                                                                                                          |
| `copyright`             | string list | `[]`    | Copyright lines printed before `texts`. Needs `texts`.                                                                                                                            |
| `texts`                 | table list  | `[]`    | License texts as `{ url = "https://...", sha256 = "<hex>" }`, one per line. Implies `text_present`. The release NOTICE downloads them for cargo crates that ship no license text. |
| `texts.member`          | string      | none    | Path of the text inside the archive at `url`. Needs `texts.text_sha256`.                                                                                                          |
| `texts.text_sha256`     | string      | none    | SHA-256 of the text at `member`. `sha256` is then the one of the archive.                                                                                                         |
| `texts.redistributable` | boolean     | `true`  | `false` records that the text may not be copied elsewhere.                                                                                                                        |
