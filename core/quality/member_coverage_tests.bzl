"""Tests that the members of a language run every tool a policy can select for its sources."""

load("//core/modules:quality_members.bzl", "QUALITY_MEMBERS")
load("//core/quality/testdata:all_languages.bzl", "FAMILY_MEMBERS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY", "uncovered_tools", "unneeded_tools")
load(":families/core.bzl", "ASCIIDOCTOR_MEMBER", "BIOME_MEMBER", "DOCSTRFMT_MEMBER", "VALE_MEMBER")
load(":families/shell_tools_member.bzl", _SHELL_FILE_MEMBER = "MEMBER")
load(":real_core.bzl", "real_member", "real_run_classes")
load(":sources.bzl", "CAPABILITIES")

visibility(["//core/quality/tests/all_languages"])

def _own(family):
    """Returns the member that the family's manifest row names."""
    return FAMILY_MEMBERS[QUALITY_MEMBERS[family]["bzl"]]

_SHARED = [BIOME_MEMBER, _own("core"), _own("text")]

_PRETTIER_REDOCLY_MEMBER = real_member(_own("javascript").cfg, shards = ["real_js_prettier_format", "real_js_redocly_lint"])

_BORROWED = {
    "api_spec": [_PRETTIER_REDOCLY_MEMBER],
    "asciidoc": [ASCIIDOCTOR_MEMBER, VALE_MEMBER],
    "avro": [_PRETTIER_REDOCLY_MEMBER],
    "cloudformation": [_PRETTIER_REDOCLY_MEMBER],
    "core": [_own("yaml")],
    "css": [_own("javascript")],
    "dockerfile": [_PRETTIER_REDOCLY_MEMBER],
    "gherkin": [_own("javascript")],
    "graphql": [_own("javascript")],
    "helm": [_PRETTIER_REDOCLY_MEMBER],
    "html": [_PRETTIER_REDOCLY_MEMBER],
    "json": [_PRETTIER_REDOCLY_MEMBER],
    "kubernetes": [_own("yaml")],
    "markdown": [_PRETTIER_REDOCLY_MEMBER, VALE_MEMBER],
    "objc": [_own("cc")],
    "php": [_PRETTIER_REDOCLY_MEMBER],
    "rst": [DOCSTRFMT_MEMBER, VALE_MEMBER],
    "xml": [_PRETTIER_REDOCLY_MEMBER],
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
