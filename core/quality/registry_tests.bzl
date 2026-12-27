"""Unit tests for the single-sourced registry."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "adapter_registry_schema_error", "family_tools", "not_applicable_error")
load(":suppression_markers.bzl", "unguarded_classes")
load(":taxonomy.bzl", "CORE_TAXONOMY", "LANG_JSON_FAMILIES", "TAXONOMY", "taxonomy_schema_error")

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
                "lang.json taxonomy rows and the core families do not overlap",
                [family for family in LANG_JSON_FAMILIES if family in CORE_TAXONOMY],
                [],
            ),
            expect_equal(
                "taxonomy keys a lang.json row by its quality family",
                [TAXONOMY["qml"], "capnp" in TAXONOMY, "capnproto" in TAXONOMY],
                [["qml"], True, False],
            ),
            expect_equal("taxonomy schema validates", taxonomy_schema_error(), ""),
            expect_equal(
                "ast_grep checks every class whose tools have markers, except notebooks: their markers sit inside JSON strings",
                unguarded_classes(),
                ["jupyter"],
            ),
            expect_equal(
                "a class that only a tool with markers checks is reported",
                unguarded_classes([struct(adapters = {"lint": ["shell"], "typecheck": ["lua"]})], ["lua"]),
                ["shell"],
            ),
            expect_equal("adapter registry schema validates", adapter_registry_schema_error(), ""),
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
                    "cc": {"format": ["clang"], "lint": ["clang", "typos"], "typecheck": []},
                    "toml": {"format": [], "lint": [], "typecheck": []},
                    "yaml": {"format": [], "lint": ["typos"], "typecheck": []},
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
