"""Config files each formatter owns, as paths under core/quality/configs/."""

visibility(["//core/..."])

CONFIG_JAVASCRIPT = [
    "eslint/frameworks.mjs",
    "eslint/frameworks/astro.mjs",
    "eslint/frameworks/mdx.mjs",
    "eslint/frameworks/react.mjs",
    "eslint/frameworks/svelte.mjs",
    "eslint/frameworks/vue.mjs",
    "eslint/config.mjs",
]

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

CONFIG_TOML = [
    "gitleaks/config.toml",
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

CONFIG_YAML = [
    "ansible_lint/config.yaml",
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

def config_labels(paths):
    """Maps tool/file paths to //core/quality/configs/<tool>:<file> labels."""
    return ["//core/quality/configs/%s:%s" % tuple(path.split("/", 1)) for path in paths]
