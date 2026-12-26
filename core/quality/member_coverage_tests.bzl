"""Tests that the members of a language run every tool a policy can select for its sources."""

load("//core/modules:quality_members.bzl", "QUALITY_MEMBERS")
load("//core/quality/testdata:all_languages.bzl", "FAMILY_MEMBERS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY", "uncovered_tools", "unneeded_tools")
load(":families/core.bzl", "ASCIIDOCTOR_MEMBER", "BIOME_MEMBER", "DOCSTRFMT_MEMBER", "VALE_MEMBER")
load(":families/go_module.bzl", "MODFMT_MEMBER")
load(":families/jupyter.bzl", "RUFF_MEMBER", "TY_MEMBER")
load(":families/pkl.bzl", "PKL_LSP_MEMBER")
load(":families/shell_tools_member.bzl", _SHELL_FILE_MEMBER = "MEMBER")
load(":families/web.bzl", "GRAPHQL_ESLINT_MEMBER", "PRETTIER_MEMBER", "PRETTIER_REDOCLY_MEMBER", "STYLELINT_MEMBER")
load(":real_core.bzl", "real_run_classes")
load(":sources.bzl", "CAPABILITIES")

visibility(["//core/quality/tests/all_languages"])

def _own(family):
    """Returns the member that the family's manifest row names."""
    return FAMILY_MEMBERS[QUALITY_MEMBERS[family]["bzl"]]

_SHARED = [BIOME_MEMBER, _own("core"), _own("text")]

_BORROWED = {
    "api_spec": [PRETTIER_REDOCLY_MEMBER],
    "asciidoc": [ASCIIDOCTOR_MEMBER, VALE_MEMBER],
    "avro": [PRETTIER_REDOCLY_MEMBER],
    "cloudformation": [PRETTIER_REDOCLY_MEMBER],
    "core": [_own("yaml")],
    "css": [PRETTIER_MEMBER, STYLELINT_MEMBER],
    "dockerfile": [PRETTIER_REDOCLY_MEMBER],
    "gherkin": [PRETTIER_MEMBER],
    "go_module": [MODFMT_MEMBER],
    "graphql": [GRAPHQL_ESLINT_MEMBER, PRETTIER_MEMBER],
    "helm": [PRETTIER_REDOCLY_MEMBER],
    "html": [PRETTIER_REDOCLY_MEMBER],
    "json": [PRETTIER_REDOCLY_MEMBER],
    "jupyter": [RUFF_MEMBER, TY_MEMBER],
    "kubernetes": [_own("yaml")],
    "markdown": [PRETTIER_REDOCLY_MEMBER, VALE_MEMBER],
    "objc": [_own("cc")],
    "php": [PRETTIER_REDOCLY_MEMBER],
    "pkl": [PKL_LSP_MEMBER],
    "rst": [DOCSTRFMT_MEMBER, VALE_MEMBER],
    "xml": [PRETTIER_REDOCLY_MEMBER],
}

_MEMBERS = {
    family: [_own(family)] + _SHARED + _BORROWED.get(family, [])
    for family in REAL_CLASS_TO_FAMILY.values()
}

def _uncovered(family, members):
    """Lists each tool and class of the family that a policy can select but none of the members runs."""
    return [
        family + ":" + gap
        for capability in CAPABILITIES
        for gap in uncovered_tools(capability, [family], real_run_classes(capability, members))
    ]

def member_coverage_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "the members of each language run every tool of its sources",
                [gap for family, members in _MEMBERS.items() for gap in _uncovered(family, members)],
                [],
            ),
            expect_equal(
                "the shell member without a recognizer runs every tool of shell sources",
                _uncovered("shell", [_SHELL_FILE_MEMBER] + _SHARED),
                [],
            ),
            expect_equal(
                "a tool that no source of the family needs is reported",
                unneeded_tools(["avro"], real_run_classes("format", [_own("yaml")])),
                ["yamlfmt"],
            ),
            expect_equal(
                "a list that lacks the member of an optional tool is reported",
                _uncovered("avro", [_own("avro"), _own("text")]),
                ["avro:format:prettier:avro"],
            ),
        ],
    )
