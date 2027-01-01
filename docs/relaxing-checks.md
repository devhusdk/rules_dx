# Relax warnings and checks

This page helps you turn off a compiler warning, a lint check or formatting for
one target, a folder or the whole repo. Everything is strict until you do.

|                   | One target                                                                                                                                                 | A folder and below, or the whole repo                                                                                                     |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Compiler warnings | [an option of the rule](#compiler-warnings-on-one-target), such as `cxxopts`                                                                               | [your own macro](#compiler-warnings-in-a-folder)                                                                                          |
| Lint              | [`dx_tool_config`](cli/commands/quality-tools.md#change-a-rule), or the tag `no-lint` or [`no-lint-<tool>`](cli/commands/quality-tools.md#skip-one-linter) | the tool's config file, [in the folder](cli/commands/config.md#config-in-a-subfolder) or [at the root](cli/commands/config.md#root-files) |
| Format            | the tag `no-format`                                                                                                                                        | the tool's config file, [in the folder](cli/commands/config.md#config-in-a-subfolder) or [at the root](cli/commands/config.md#root-files) |

The setting closest to the code wins. One exception: a config set in `.bazelrc`
replaces the config files in folders.

Some tools read a config only at the root, or have none. To skip one in a folder,
put its tag in [your own macro](#skip-lint-or-format-in-a-folder). To skip it in
the whole repo, [leave the tool out](cli/commands/quality.md#choose-tools). To
silence one place in the code, such as a Clippy lint, use
[a comment](cli/commands/quality.md#silence-one-finding).

A linter can report the same code as the compiler. Turning off
`-Wold-style-cast` does not turn off the cast check of `clang_tidy`; change that
one in the Lint row.

## Compiler warnings on one target

When a warning fails the build, dx names the setting that turns it off. Put it on
the target in its `BUILD.bazel`:

```starlark
cc_library(
    name = "parser",
    srcs = ["parser.cc"],
    cxxopts = ["-Wno-old-style-cast"],
)
```

Other warnings still fail the build. The guide of each language names its option.
It also names the setting that lets all warnings of a target pass, such as
`copts = ["-Wno-error"]` for C++. Erlang, Elixir and Fortran have no compiler flag
for that; set `warnings_as_errors = False` there.

## Compiler warnings in a folder

A macro is a function that declares targets. Write one that adds your flags, and
tell `dx generate` to use it instead of `cc_library`.

1. Write the macro in `legacy/defs.bzl`:

   ```starlark
   """Rules for old code."""

   load("@rules_dx//cc:defs.bzl", "cc_library")

   def legacy_cc_library(name, cxxopts = [], **kwargs):
       cc_library(
           name = name,
           cxxopts = ["-Wno-old-style-cast"] + cxxopts,
           **kwargs,
       )
   ```

2. Add this line at the top of `legacy/BUILD.bazel`. Create the file if it is
   missing.

   ```starlark
   # gazelle:map_kind cc_library legacy_cc_library //legacy:defs.bzl
   ```

3. Run `dx generate --apply`. It changes the targets in `legacy` and the folders
   below, and uses the macro for new ones.

Each rule needs its own macro and line, so add one for `cc_test` and `cc_binary`
if you have them. Other languages whose option is a list of flags work the same
way. For Rust, wrap `rust_library` and add
`rustc_flags = ["-Aunused_variables"] + rustc_flags`.

### The whole repo

Put the line in the `BUILD.bazel` at the root, and the macro in a folder such as
`tools`, which needs a `BUILD.bazel` too:

```starlark
# gazelle:map_kind cc_library my_cc_library //tools:defs.bzl
```

### A folder inside a relaxed folder

The nearest line wins. To relax more, call the outer macro from the inner one, in
`legacy/vendored/defs.bzl`:

```starlark
"""Rules for vendored code."""

load("//legacy:defs.bzl", "legacy_cc_library")

def vendored_cc_library(name, cxxopts = [], **kwargs):
    legacy_cc_library(
        name = name,
        cxxopts = ["-Wno-shadow"] + cxxopts,
        **kwargs,
    )
```

Then add its line to `legacy/vendored/BUILD.bazel`.

### A strict folder inside a relaxed folder

Point the line of the strict folder at the rule itself, and run
`dx generate --apply`:

```starlark
# gazelle:map_kind cc_library cc_library @rules_dx//cc:defs.bzl
```

To keep a single target strict, see
[macros in place of rules](cli/commands/generate.md#macros-in-place-of-rules).

### Skip lint or format in a folder

Follow [the steps above](#compiler-warnings-in-a-folder), but let the macro add
tags. To change warnings too, put both in one macro:

```starlark
def legacy_cc_library(name, tags = [], **kwargs):
    cc_library(
        name = name,
        tags = ["no-lint-clang_tidy", "no-format"] + tags,
        **kwargs,
    )
```

### Back to strict

Remove the flag or tag from the macro. All its targets are strict again.

To remove the macro too, delete the `map_kind` line and change the targets back
to `cc_library` yourself.
