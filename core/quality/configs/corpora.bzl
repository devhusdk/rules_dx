"""Config files each formatter owns, as paths under core/quality/configs/."""

visibility(["//core/..."])

CONFIG_ELIXIR = [
    "credo/config.exs",
    "mix_format/config.exs",
]

CONFIG_JAVASCRIPT = ["eslint/config.mjs"]

CONFIG_JSON = [
    "bicep/config.bicepconfig.json",
    "biome/config.json",
    "buildifier/config.json",
    "fsharplint/config.json",
    "govet/config.json",
    "gplint/config.json",
    "graphql_eslint/config.json",
    "luals/config.json",
    "prettier/config.json",
    "stylelint/config.json",
    "swift_format/config.json",
    "swift_lint/config.json",
    "tsconfig/config.json",
]

CONFIG_POWERSHELL = ["psscriptanalyzer/config.psd1"]

CONFIG_TOML = [
    "fortitude/config.toml",
    "pydoclint/config.toml",
    "lychee/config.toml",
    "docstrfmt/config.toml",
    "mbake/config.toml",
    "julialint/config.toml",
    "ruff/config.toml",
    "rustfmt/config.toml",
    "selene/config.toml",
    "taplo/config.toml",
    "tombi/config.toml",
    "stylua/config.toml",
    "ty/config.toml",
    "typos/config.toml",
]

CONFIG_XML = [
    "phpcs/config.xml",
    "pmd/config.xml",
    "spotbugs/config.xml",
]

CONFIG_YAML = [
    "ansible_lint/config.yaml",
    "ast_grep/ban.yml",
    "ast_grep/config.yml",
    "cfn_lint/config.yaml",
    "buf/config.yaml",
    "dart/config.yaml",
    "detekt/config.yml",
    "hadolint/config.yaml",
    "gersemi/config.yaml",
    "hlint/config.yaml",
    "redocly/config.yaml",
    "regal/config.yaml",
    "rubocop/config.yml",
    "swiftlint/config.yml",
    "yamlfmt/config.yaml",
    "yamllint/config.yaml",
]

_LISTED_BY_THEIR_PACKAGE = [
    "ast_grep/ban.yml",
    "ast_grep/config.yml",
    "fortitude/config.toml",
    "pydoclint/config.toml",
    "rustfmt/config.toml",
    "selene/config.toml",
    "stylua/config.toml",
    "ty/config.toml",
]

def without_owner(paths):
    """Returns the tool/file paths that dx generate puts in no target of their own package."""
    return [path for path in paths if path not in _LISTED_BY_THEIR_PACKAGE]

def config_labels(paths):
    """Maps tool/file paths to //core/quality/configs/<tool>:<file> labels."""
    return ["//core/quality/configs/%s:%s" % tuple(path.split("/", 1)) for path in paths]
