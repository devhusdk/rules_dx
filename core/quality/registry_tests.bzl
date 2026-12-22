"""Unit tests for the single-sourced registry."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "REAL_ADAPTERS", "adapter_registry_schema_error", "family_tools", "not_applicable_error")
load(":curated_defaults.bzl", "CURATED_DEFAULTS")
load(":taxonomy.bzl", "CLASS_TO_FAMILY", "CORE_TAXONOMY", "LANG_JSON_FAMILIES", "TAXONOMY", "TAXONOMY_CLASSES", "taxonomy_schema_error")

visibility(["//core/quality/tests"])

_A = {"ty": {"typecheck": ["python"]}}
_C = {"python": "python", "yaml": "yaml"}

def registry_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "taxonomy rejects a class under two families",
                taxonomy_schema_error({"a": ["x"], "b": ["x"]}),
                "taxonomy: class 'x' listed under both 'a' and 'b'",
            ),
            expect_equal(
                "taxonomy rejects a family without classes",
                taxonomy_schema_error({"a": []}),
                "taxonomy: family 'a' has no classes",
            ),
            expect_equal(
                "every taxonomy class maps to a family",
                sorted(CLASS_TO_FAMILY.keys()),
                TAXONOMY_CLASSES,
            ),
            expect_equal(
                "lang.json taxonomy rows and the core families do not overlap",
                [family for family in LANG_JSON_FAMILIES if family in CORE_TAXONOMY],
                [],
            ),
            expect_equal(
                "taxonomy keys a lang.json row by its quality family",
                [TAXONOMY["qml"], "capnp" in TAXONOMY, "capnproto" in TAXONOMY],
                [["qml"], True, False],
            ),
            expect_equal(
                "taxonomy keeps the lang.json classes",
                [TAXONOMY["cc"], TAXONOMY["go"]],
                [["c", "cpp"], ["go"]],
            ),
            expect_equal(
                "taxonomy keeps the core family classes",
                TAXONOMY["json"],
                ["json", "json5", "jsonc"],
            ),
            expect_equal(
                "csharp, cuda and fsharp taxonomy rows come from lang.json",
                [family in LANG_JSON_FAMILIES and family not in CORE_TAXONOMY for family in ["csharp", "cuda", "fsharp"]],
                [True, True, True],
            ),
            expect_equal("taxonomy schema validates", taxonomy_schema_error(), ""),
            expect_equal("adapter registry schema validates", adapter_registry_schema_error(), ""),
            expect_equal(
                "every curated family is in the taxonomy",
                [family for family in CURATED_DEFAULTS if family not in TAXONOMY],
                [],
            ),
            expect_equal(
                "every curated tool has an adapter for a class of its family",
                [
                    family + " " + capability + " " + tool
                    for family, capabilities in CURATED_DEFAULTS.items()
                    for capability, tools in capabilities.items()
                    for tool in tools
                    if not [class_id for class_id in REAL_ADAPTERS.get(tool, {}).get(capability, []) if CLASS_TO_FAMILY[class_id] == family]
                ],
                [],
            ),
            expect_equal(
                "a family supports the tools with an adapter for one of its classes",
                family_tools(
                    {
                        "typos": {"lint": ["c", "cpp", "yaml"]},
                        "clang": {"format": ["cpp"], "lint": ["cpp"]},
                    },
                    {"c": "cc", "cpp": "cc", "toml": "toml", "yaml": "yaml"},
                ),
                {
                    "cc": {"audit": [], "format": ["clang"], "lint": ["clang", "typos"], "typecheck": []},
                    "toml": {"audit": [], "format": [], "lint": [], "typecheck": []},
                    "yaml": {"audit": [], "format": [], "lint": ["typos"], "typecheck": []},
                },
            ),
            expect_equal(
                "not-applicable validation accepts and rejects",
                [
                    not_applicable_error({"typecheck": {"yaml": "data"}}, _A, _C),
                    not_applicable_error({"bogus": {"yaml": "data"}}, _A, _C),
                    not_applicable_error({"typecheck": {"nope": "data"}}, _A, _C),
                    not_applicable_error({"typecheck": {"yaml": ""}}, _A, _C),
                    not_applicable_error({"typecheck": {"python": "x"}}, _A, _C),
                    not_applicable_error({"format": {"yaml": "data"}}, _A, _C),
                    not_applicable_error({"format": {"python": "x"}}, {"ruff": {"format": ["python"]}}, _C),
                ],
                [
                    "",
                    "not applicable: unknown capability 'bogus'",
                    "not applicable: unknown family 'nope' for typecheck",
                    "not applicable: empty reason for typecheck:yaml",
                    "not applicable: typecheck:python contradicts tool 'ty'",
                    "",
                    "not applicable: format:python contradicts tool 'ruff'",
                ],
            ),
        ],
    )
