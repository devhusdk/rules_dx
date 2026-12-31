"""Renders the quality configs page from core/quality/tools.bzl."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/quality:tool_config_docs.bzl", "config_source_list", "default_tools_table", "off_tools_list", "tool_config_table")

visibility(["//docs"])

_INTRO = [
    "# Quality configs",
    "",
    "This page shows you which config file each tool reads and which tools run by default.",
    "",
    "rules_dx ships a strict config for most tools. They are in [`core/quality/configs`](https://github.com/devhusdk/rules_dx/tree/main/core/quality/configs). To use your own, see [Change a rule](cli/commands/quality-tools.md#change-a-rule).",
    "",
    "## Native files",
    "",
    "- **Root file:** dx uses this file when it is at the root of your workspace. When a tool lists more than one, dx uses the first one it finds. `none` means dx looks for no file there. For some tools, dx [makes the root file](cli/commands/config.md#root-files) when you have none.",
    "- **File you can bind:** the name your file must end in when you bind it with `dx_tool_config`.",
    "- **`dx config override` writes:** the copy of the shipped config that `dx config override <tool>` makes at the root for you to edit.",
    "- **Works in a subfolder:** `yes` means a root file name also works in a folder. That file [applies to the files below it](cli/commands/config.md#config-in-a-subfolder).",
    "",
]

_CONFIG_SOURCES = [
    "",
    "These shipped configs build on rules from the tool's own project:",
    "",
]

_DEFAULT_TOOLS = [
    "",
    "## Default tools",
    "",
    "Each language runs these tools unless a `dx.tools` tag in `MODULE.bazel` changes them.",
    "",
]

_OFF_TOOLS = [
    "",
    "These tools support a language but do not run by default:",
    "",
]

def quality_configs_page():
    """Returns the lines of the quality configs page."""
    return _INTRO + tool_config_table() + _CONFIG_SOURCES + config_source_list() + _DEFAULT_TOOLS + default_tools_table() + _OFF_TOOLS + off_tools_list()

def quality_configs_docs(name, page):
    """Declares the generated quality configs page."""
    write_file(
        name = name,
        out = page,
        content = quality_configs_page() + [""],
    )
