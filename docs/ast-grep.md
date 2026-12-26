# Block lint suppressions

This page helps you stop lint suppressions, such as `# noqa`, `// NOLINT`, `eslint-disable` and `@SuppressWarnings`, from reaching your tree.

## Turn it on

Some languages run `ast_grep` by default; [Default tools](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists them. For another language, add it to the lint tools in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "python", lint = ["+ast_grep"])
dx.tools(language = "typescript", lint = ["+ast_grep"])
```

Then run the check:

```sh
dx check
```

Each suppression is a finding on its line, with the rule id `<tool>_suppression`, such as `ruff_suppression`. Remove it and fix what the linter reported instead.

## What it checks

`ast_grep` covers the suppression markers of the linters and compilers dx runs: comments, annotations, attributes and pragmas. The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists its languages.

- A marker inside a string is not a finding. In a file type that ast-grep has no parser for, such as Vue, TOML or a `Dockerfile`, this holds for a string on one line only.
- Jupyter notebooks are not checked.
- Some tools report their own suppressions, such as `buf`. `ast_grep` leaves those to the tool.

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

Then point the tool at it in your root `.bazelrc`, after the line that imports `.dx/bazelrc`:

```text
build --@rules_dx//config:config_ast_grep=//:ast_grep
```
