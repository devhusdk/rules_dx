# Block lint suppressions

This page helps you control lint suppressions, such as `# noqa`, `// NOLINT`, `eslint-disable` and `@SuppressWarnings`, in your tree.

## Run it

`ast_grep` runs by default for every language it covers:

```sh
dx lint
```

A suppression without a reason is a finding with the rule id
`<tool>_suppression`, such as `ruff_suppression`. Fix what the linter reported,
or give a reason.

## Give a reason

Most tools accept an ignore that names the rule and gives a reason:

```python
import os  # noqa: F401 the plugin loads it
```

The finding shows the form to write. For example:

| Tool                | Form                                                           |
| ------------------- | -------------------------------------------------------------- |
| `buildifier`        | `# <reason> buildifier: disable=<rule>`                        |
| `clang_tidy`        | `// NOLINT(<rule>): <reason>`                                  |
| `csc`, `roslyn`     | `#pragma warning disable <rule> // <reason>`                   |
| `eslint`            | `// eslint-disable-next-line <rule> -- <reason>`               |
| `pydoclint`, `ruff` | `# noqa: <rule> <reason>`                                      |
| `shellcheck`        | `# shellcheck disable=<rule> # <reason>`                       |
| `spotbugs`          | `@SuppressFBWarnings(value = "<rule>", justification = "...")` |

For some tools, the reason goes on the line above:

```yaml
# the vendor file needs it
# yamllint disable-line rule:truthy
on: push
```

- When the message shows this form for a comment, put only the rule in the
  ignore. Text after it can break it.
- For an ignore that is code, such as `@SuppressWarnings` or `@Suppress`, a
  comment after it on the same line works too.
- The comment must be directly above, and each ignore needs its own reason.
- Don't write a rule name in a `djlint` reason: djlint reads it as a rule.
- Put a `buildifier` reason before the ignore. Words after `disable=` turn off
  any warning they name.
- An ignore that names no rule (bare, `all` or `*`) fails even with a reason.
- Other tools, such as `sqlfluff`, allow no ignores. Fix the cause.

## Skipped tests and disabled warnings

These two findings also need a fix or a comment on the line above:

| Rule               | Finds                                                                                                                                                                          |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `skipped_test`     | C++ `DISABLED_` tests, `GTEST_SKIP()` and `SKIP()` with no message, hidden or failing Catch2 tags, `doctest::skip()`, Java and Kotlin `@Ignore` and `@Disabled` with no reason |
| `disabled_warning` | `-w` and `-Wno-*` in the `copts`, `cxxopts` or `conlyopts` of a `BUILD` or `.bzl` file                                                                                         |

```cpp
// needs a GPU
TEST(Kernel, DISABLED_Launch) {}
```

## Ban every suppression

To report an ignore even when it gives a reason, add this line to your root `.bazelrc`, after the line that imports `.dx/bazelrc`:

```text
build --@rules_dx//config:config_ast_grep=@rules_dx//core/quality/configs/ast_grep:ban
```

## What it checks

`ast_grep` covers the suppression comments, annotations, attributes and pragmas
of the linters and compilers dx runs. The
[support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html)
lists its languages. In a notebook it checks Python code only, and it leaves
tools that report their own suppressions, such as `buf`, to them.

## Turn it off

In `MODULE.bazel`, remove it from a language's lint tools:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "java", lint = ["-ast_grep"])
```

## Use your own rules

Write an
[ast-grep rule file](https://ast-grep.github.io/guide/rule-config.html) to
replace the shipped rules, and bind it in a `BUILD.bazel`:

```starlark
load("@rules_dx//core:defs.bzl", "dx_tool_config")

dx_tool_config(
    name = "ast_grep",
    src = "ast_grep.yml",
    tool = "ast_grep",
)
```

Point the tool at it in `.bazelrc`, after the line that imports `.dx/bazelrc`:

```text
build --@rules_dx//config:config_ast_grep=//:ast_grep
```

To ban every suppression with your own rules, set `ignores: banned` under
`metadata` in one of them. The built-in rules for file types ast-grep can't
parse always run.
