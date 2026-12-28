# Block lint suppressions

This page helps you control lint suppressions, such as `# noqa`, `// NOLINT`, `eslint-disable` and `@SuppressWarnings`, in your tree.

## Run it

`ast_grep` runs by default for every language it covers. Run the lint check:

```sh
dx lint
```

A suppression without a reason is a finding on its line, with the rule id `<tool>_suppression`, such as `ruff_suppression`. Remove it and fix what the linter reported, or give a reason.

## Give a reason

For most tools, an ignore passes when it names the rule, where the tool takes one, and gives a reason next to it:

```python
import os  # noqa: F401 the plugin loads it
```

Without them it is a finding, and the message shows the form to write. For example:

| Tool                | Form                                                           |
| ------------------- | -------------------------------------------------------------- |
| `buildifier`        | `# <reason> buildifier: disable=<rule>`                        |
| `clang_tidy`        | `// NOLINT(<rule>): <reason>`                                  |
| `csc`, `roslyn`     | `#pragma warning disable <rule> // <reason>`                   |
| `eslint`            | `// eslint-disable-next-line <rule> -- <reason>`               |
| `pydoclint`, `ruff` | `# noqa: <rule> <reason>`                                      |
| `shellcheck`        | `# shellcheck disable=<rule> # <reason>`                       |
| `spotbugs`          | `@SuppressFBWarnings(value = "<rule>", justification = "...")` |

For some tools, the reason goes in a comment on the line above the ignore:

```yaml
# the vendor file needs it
# yamllint disable-line rule:truthy
on: push
```

- When the message shows this form and the ignore is a comment, write only the rule in it. Text after the rule can break the ignore, so dx takes the reason from the line above only.
- For an ignore that is code, such as `@SuppressWarnings`, `@Suppress`, `@nowarn` or `-dialyzer(...)`, a comment after it on the same line works too.
- The comment must be right above the ignore, with no blank line between them.
- Each ignore on a line needs its own reason. A comment that follows the ignore, such as `# noqa: F401  # pragma: no cover`, is not a reason.
- A reason needs a letter. Do not write a rule name in a `djlint` reason: djlint reads it as one more rule.
- Write a `buildifier` reason before the ignore. buildifier also turns off each warning whose name is in the text after `disable=`: `# buildifier: disable=print it loads x` turns off `load` too.
- An ignore that names no rule fails too, even with a reason. `all` and `*` are not rules. `ruff` or `ty` reports a bare `# noqa` or `# ty: ignore`.
- For the other tools, such as `sqlfluff`, an ignore is a finding even with a reason. The message then says to fix the cause.

## Ban every suppression

To report an ignore even when it gives a reason, add this line to your root `.bazelrc`, after the line that imports `.dx/bazelrc`:

```text
build --@rules_dx//config:config_ast_grep=@rules_dx//core/quality/configs/ast_grep:ban
```

## What it checks

`ast_grep` covers the suppression markers of the linters and compilers dx runs: comments, annotations, attributes and pragmas. The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists its languages.

- A marker inside a string is not a finding. In a file type that ast-grep has no parser for, such as Vue, TOML or a `Dockerfile`, this holds for a string on one line only.
- In a Jupyter notebook, it checks the code when the language is Python. For a notebook in another language, dx reports `not-a-python-notebook` as an info finding.
- Some tools report their own suppressions, such as `buf`. `ast_grep` leaves those to the tool.

## Turn it off

Take it out of the lint tools of a language in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "java", lint = ["-ast_grep"])
```

## Use your own rules

rules_dx ships rules for the file types ast-grep parses. The rules for other file types are built in and always run with the tool. To replace the shipped rules, write an [ast-grep rule file](https://ast-grep.github.io/guide/rule-config.html) and bind it in a `BUILD.bazel` file:

```starlark
load("@rules_dx//core:defs.bzl", "dx_tool_config")

dx_tool_config(
    name = "ast_grep",
    src = "ast_grep.yml",
    tool = "ast_grep",
)
```

To ban every suppression with your own rules, set `ignores: banned` under `metadata` in one of them.

Then point the tool at it in your root `.bazelrc`, after the line that imports `.dx/bazelrc`:

```text
build --@rules_dx//config:config_ast_grep=//:ast_grep
```
