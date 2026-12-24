"""Unit tests for the curated defaults."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY")
load(":curated_defaults.bzl", "CORE_DEFAULTS", "CURATED_DEFAULTS", "LANG_JSON_DEFAULTS")
load(":tool_config_docs.bzl", "default_tools_table", "tool_config_table")
load(":tool_defs.bzl", "is_canonical_token")
load(":tools.bzl", "TOOLS")

visibility(["//core/quality/tests"])

_OPT_IN = "opt-in family with no curated defaults"

LINT_DEBT = {
    "ansible": _OPT_IN,
    "asciidoc": _OPT_IN,
    "csharp": _OPT_IN,
    "css": _OPT_IN,
    "cue": _OPT_IN,
    "elixir": _OPT_IN,
    "erlang": _OPT_IN,
    "fsharp": _OPT_IN,
    "gherkin": _OPT_IN,
    "go_module": "modfmt formats go.mod; no go.mod linter is pinned",
    "graphql": "graphql_eslint is opt-in",
    "haskell": "hlint is opt-in",
    "html": "no plain HTML linter is pinned",
    "html_template": _OPT_IN,
    "jsonnet": _OPT_IN,
    "latex": _OPT_IN,
    "objc": "clang_tidy is opt-in for Objective-C",
    "ocaml": "zanuda is opt-in",
    "php": _OPT_IN,
    "pkl": _OPT_IN,
    "rst": _OPT_IN,
    "ruby": _OPT_IN,
    "sql": _OPT_IN,
    "typst": _OPT_IN,
}

def _families():
    found = {family: True for family in CURATED_DEFAULTS}
    for tool in TOOLS:
        for classes in tool.adapters.values():
            for class_id in classes:
                found[REAL_CLASS_TO_FAMILY[class_id]] = True
    return sorted(found.keys())

def _lint_debt():
    """Returns the families with no default linter besides typos."""
    return [
        family
        for family in _families()
        if not [tool for tool in CURATED_DEFAULTS.get(family, {"lint": []})["lint"] if tool != "typos"]
    ]

def _curated_schema_error():
    """Validates the curated-defaults schema."""
    for family in CURATED_DEFAULTS:
        if not is_canonical_token(family):
            return "curated defaults: non-canonical family '" + str(family) + "'"
        entry = CURATED_DEFAULTS[family]
        if sorted(entry.keys()) != ["format", "lint", "typecheck"]:
            return "curated defaults: family '" + family + "' must carry exactly format/lint/typecheck"
        for capability in entry:
            for tool in entry[capability]:
                if not is_canonical_token(tool):
                    return "curated defaults: non-canonical tool '" + str(tool) + "' for family '" + family + "'"
    return ""

def curated_defaults_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "every family's default lint holds more than typos, or is lint debt",
                [family for family in _lint_debt() if family not in LINT_DEBT],
                [],
            ),
            expect_equal(
                "every lint debt entry is still needed",
                [family for family in LINT_DEBT if family not in _lint_debt()],
                [],
            ),
            expect_equal(
                "curated manifest schema validates",
                _curated_schema_error(),
                "",
            ),
            expect_equal(
                "lang.json curated rows and the core rows do not overlap",
                [family for family in LANG_JSON_DEFAULTS if family in CORE_DEFAULTS],
                [],
            ),
            expect_equal(
                "the config table lists only files dx reads and copies dx can write",
                [
                    row
                    for row in tool_config_table()
                    if row.startswith(("| `ast_grep` ", "| `clippy` ", "| `eslint` ", "| `ruff` ", "| `tsc` "))
                ],
                [
                    "| `ast_grep` | none | `*.yml` | none |",
                    "| `clippy` | `.clippy.toml`, `clippy.toml` | none | none |",
                    "| `eslint` | `eslint.config.mjs`, `eslint.config.js`, `eslint.config.cjs` | `*.js`, `*.mjs`, `*.cjs` | `eslint.config.mjs` |",
                    "| `ruff` | `.ruff.toml`, `ruff.toml` | `*.toml` | `ruff.toml` |",
                    "| `tsc` | none | none | none |",
                ],
            ),
            expect_equal(
                "the default tools table has one row per curated family",
                len(default_tools_table()),
                2 + len(CURATED_DEFAULTS),
            ),
            expect_equal(
                "the default tools table names each tool and marks an empty capability disabled",
                [row for row in default_tools_table() if row.startswith("| `core` ")],
                ["| `core` | `yamlfmt` | `actionlint`, `zizmor` | disabled |"],
            ),
        ],
    )
