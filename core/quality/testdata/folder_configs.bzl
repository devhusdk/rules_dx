"""The tools and the folders of the fixtures that run on the config of their folder."""

visibility(["//core/quality/testdata/..."])

_PACKAGE = "core/quality/testdata/folder_configs"

FOLDER_TOOLS = {
    "clang_format": struct(capability = "format", config = ".clang-format", file = "dirty.c", source_class = "c"),
    "clang_tidy": struct(capability = "lint", config = ".clang-tidy", file = "dirty.c", source_class = "c"),
    "hadolint": struct(capability = "lint", config = ".hadolint.yaml", file = "Dockerfile", source_class = "dockerfile"),
    "stylua": struct(capability = "format", config = "stylua.toml", file = "dirty.lua", source_class = "lua"),
    "yamlfmt": struct(capability = "format", config = ".yamlfmt", file = "dirty.yaml", source_class = "yaml"),
    "yamllint": struct(capability = "lint", config = ".yamllint", file = "dirty.yaml", source_class = "yaml"),
}

def folder_sources(file):
    """Returns the copies of a fixture file, one per folder."""
    return [folder + "/" + file for folder in ["outside", "relaxed", "relaxed/below", "relaxed/strict"]]

def nested_configs(file):
    """Returns the nested attr of a dx_tool_config for the two folders that hold a config of that name."""
    return {folder + "/" + file: _PACKAGE + "/" + folder for folder in ["relaxed", "relaxed/strict"]}

def folder_paths(folders, file):
    """Returns the workspace path of a fixture file in each folder."""
    return ["/".join([_PACKAGE, folder, file]) for folder in folders]
