# Block lint suppressions

This page helps you control lint suppressions, such as `# noqa`, `// NOLINT`, `eslint-disable` and `@SuppressWarnings`, in your tree.

## Run it

`ast_grep` runs by default for every language it covers. Run the lint check:

```sh
dx lint
```

Each suppression is a finding on its line, with the rule id `<tool>_suppression`, such as `ruff_suppression`. Remove it and fix what the linter reported instead.

## Give a reason

An ignore of `pydoclint`, `ruff` or `ty` passes when it names the rule and gives a reason in the same comment:

```python
import os  # noqa: F401 the plugin loads it
```

Without a reason it is a finding, and the message shows the form to write. Each ignore on a line needs its own reason. An ignore that names no rule, such as a bare `# noqa`, is a finding of `ruff` or `ty`.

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

The shipped rules for the file types ast-grep parses are in [`core/quality/configs/ast_grep`](https://github.com/devhusdk/rules_dx/tree/main/core/quality/configs/ast_grep). The rules for other file types are built in and always run with the tool. To replace the shipped rules, write an [ast-grep rule file](https://ast-grep.github.io/guide/rule-config.html) and bind it in a `BUILD.bazel` file:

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
