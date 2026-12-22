"""Curated quality defaults."""

load("//core/modules:langs.bzl", "CORE_FAMILIES", "LANGS")

visibility(["//config/...", "//core/quality/..."])

CORE_DEFAULTS = {
    family: row["defaults"]
    for family, row in CORE_FAMILIES.items()
    if "defaults" in row
}

LANG_JSON_DEFAULTS = {
    row["quality"].get("family", lang): row["quality"]["defaults"]
    for lang, row in LANGS.items()
    if "defaults" in row.get("quality", {})
}

_ROWS = CORE_DEFAULTS | LANG_JSON_DEFAULTS

CURATED_DEFAULTS = {family: _ROWS[family] for family in sorted(_ROWS.keys())}

CROSS_FAMILY_TOOLS = [
    "biome",
    "lychee",
    "markdown_check",
    "prettier",
    "trivy_config",
    "tsc",
    "typos",
    "yamlfmt",
]
