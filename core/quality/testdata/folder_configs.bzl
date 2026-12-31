"""The tools and the folders of the fixtures that run on the config of their folder."""

visibility(["//core/quality/testdata/..."])

_PACKAGE = "core/quality/testdata/folder_configs"

FOLDER_TOOLS = {
    "cfn_lint": struct(capability = "lint", config = ".cfnlintrc", file = "stack.yaml", source_class = "cloudformation"),
    "checkmake": struct(capability = "lint", config = "checkmake.ini", file = "dirty.mk", source_class = "make"),
    "clang_format": struct(capability = "format", config = ".clang-format", file = "dirty.c", source_class = "c"),
    "clang_tidy": struct(capability = "lint", config = ".clang-tidy", file = "dirty.c", source_class = "c"),
    "cmakelint": struct(capability = "lint", config = ".cmakelintrc", file = "CMakeLists.txt", source_class = "cmake"),
    "csharpier": struct(capability = "format", config = ".csharpierrc", file = "Dirty.cs", source_class = "csharp"),
    "docstrfmt": struct(capability = "format", config = "docstrfmt.toml", file = "dirty.rst", source_class = "rst"),
    "dscanner": struct(capability = "lint", config = "dscanner.ini", file = "dirty.d", source_class = "d"),
    "fortitude": struct(capability = "lint", config = ".fortitude.toml", file = "dirty.f90", source_class = "fortran"),
    "fsharplint": struct(capability = "lint", config = "fsharplint.json", file = "Dirty.fs", source_class = "fsharp"),
    "gersemi": struct(capability = "format", config = ".gersemirc", file = "CMakeLists.txt", source_class = "cmake"),
    "gplint": struct(capability = "lint", config = ".gplintrc", file = "dirty.feature", source_class = "gherkin"),
    "hadolint": struct(capability = "lint", config = ".hadolint.yaml", file = "Dockerfile", source_class = "dockerfile"),
    "hlint": struct(capability = "lint", config = ".hlint.yaml", file = "Dirty.hs", source_class = "haskell"),
    "lychee": struct(capability = "lint", config = "lychee.toml", file = "dirty.rst", source_class = "rst"),
    "mbake": struct(capability = "format", config = ".bake.toml", file = "dirty.mk", source_class = "make"),
    "perlcritic": struct(capability = "lint", config = ".perlcriticrc", file = "dirty.pm", source_class = "perl"),
    "perltidy": struct(capability = "format", config = ".perltidyrc", file = "dirty.pm", source_class = "perl"),
    "phpcs": struct(capability = "lint", config = "phpcs.xml", file = "dirty.php", source_class = "php"),
    "prettier": struct(capability = "format", config = ".prettierrc", file = "dirty.css", source_class = "css"),
    "psscriptanalyzer": struct(capability = "lint", config = "PSScriptAnalyzerSettings.psd1", file = "dirty.ps1", source_class = "powershell"),
    "qmlformat": struct(capability = "format", config = ".qmlformat.ini", file = "Dirty.qml", source_class = "qml"),
    "qmllint": struct(capability = "lint", config = ".qmllint.ini", file = "Dirty.qml", source_class = "qml"),
    "redocly": struct(capability = "lint", config = "redocly.yaml", file = "openapi.yaml", source_class = "api_spec"),
    "rustfmt": struct(capability = "format", config = "rustfmt.toml", file = "dirty.rs", source_class = "rust"),
    "scalafix": struct(capability = "lint", config = ".scalafix.conf", file = "Dirty.scala", source_class = "scala"),
    "selene": struct(capability = "lint", config = "selene.toml", file = "dirty.lua", source_class = "lua"),
    "shellcheck": struct(capability = "lint", config = ".shellcheckrc", file = "dirty.sh", source_class = "shell"),
    "sqlfluff": struct(capability = "lint", config = ".sqlfluff", file = "dirty.sql", source_class = "sql"),
    "stylelint": struct(capability = "lint", config = ".stylelintrc.json", file = "dirty.css", source_class = "css"),
    "stylua": struct(capability = "format", config = "stylua.toml", file = "dirty.lua", source_class = "lua"),
    "swift_format": struct(capability = "format", config = ".swift-format", file = "Dirty.swift", source_class = "swift"),
    "swift_lint": struct(capability = "lint", config = ".swift-format", file = "Dirty.swift", source_class = "swift"),
    "taplo": struct(capability = "format", config = ".taplo.toml", file = "dirty.toml", source_class = "toml"),
    "tflint": struct(capability = "lint", config = ".tflint.hcl", file = "dirty.tf", source_class = "terraform"),
    "typos": struct(capability = "lint", config = "typos.toml", file = "dirty.txt", source_class = "text"),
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
