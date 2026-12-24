# Block lint suppression comments

This page helps you stop `# noqa`, `eslint-disable`, `biome-ignore`, `rubocop:disable` and `stylelint-disable` comments from reaching your tree.

## Turn it on

Add `ast_grep` to the lint tools of each family you want checked, in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "python", lint = ["+ast_grep"])
dx.tools(language = "typescript", lint = ["+ast_grep"])
```

Then run the check:

```sh
dx check
```

Each suppression comment is a finding on its line, with the rule id `<tool>_suppression`, such as `ruff_suppression`. Remove the comment and fix what the linter reported instead.

`ast_grep` lints the `css`, `javascript`, `json`, `python`, `ruby` and `typescript` families. It reads only comments, so a marker inside a string is not a finding.

## Use your own rules

The shipped rules are in [`core/quality/configs/ast_grep`](https://github.com/devhusdk/rules_dx/tree/main/core/quality/configs/ast_grep). To replace them, write an [ast-grep rule file](https://ast-grep.github.io/guide/rule-config.html) and bind it in a `BUILD.bazel` file:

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
