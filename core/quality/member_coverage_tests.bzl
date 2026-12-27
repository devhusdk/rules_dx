"""Tests that the members of a language run every tool a policy can select for its sources."""

load("@dx_langs//:langs.bzl", "CORE_FAMILIES", "LANGS")
load("//core/quality/testdata:all_languages.bzl", "FAMILY_MEMBERS", "SHARD_ASPECTS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing/conformance:quality.bzl", "QUALITY_ASPECTS")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY", "uncovered_tools")
load(":families/core.bzl", "ASCIIDOCTOR_MEMBER", "BIOME_MEMBER", "DOCSTRFMT_MEMBER", "VALE_MEMBER")
load(":families/pkl.bzl", "PKL_LSP_MEMBER")
load(":families/shell_tools_member.bzl", _SHELL_FILE_MEMBER = "MEMBER")
load(":families/web.bzl", "GRAPHQL_ESLINT_MEMBER", "PRETTIER_MEMBER", "PRETTIER_REDOCLY_MEMBER", "STYLELINT_MEMBER")
load(":real_core.bzl", "real_run_classes")
load(":sources.bzl", "CAPABILITIES")

visibility(["//core/quality/tests/all_languages"])

_FAMILY_FILES = {
    row["quality"].get("family", lang): row["quality"]["bzl"]
    for lang, row in LANGS.items()
    if "quality" in row
} | {family: row["bzl"] for family, row in CORE_FAMILIES.items()}

def _own(family):
    """Returns the member that the family's manifest row names."""
    return FAMILY_MEMBERS["@rules_dx//" + _FAMILY_FILES[family]]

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
    "graphql": [GRAPHQL_ESLINT_MEMBER, PRETTIER_MEMBER],
    "helm": [PRETTIER_REDOCLY_MEMBER],
    "html": [PRETTIER_REDOCLY_MEMBER],
    "json": [PRETTIER_REDOCLY_MEMBER],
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

def _untested(lang, aspects_of):
    """Lists the format and lint shards of the language's member that no conformance subject runs."""
    shards = FAMILY_MEMBERS["@rules_dx//" + LANGS[lang]["quality"]["bzl"]].cfg.shards
    return [
        lang + ":" + name
        for name, shard in shards.items()
        if shard["capability"] in ["format", "lint"] and SHARD_ASPECTS[name] not in aspects_of[shard["capability"]]
    ]

def _aspects_by_capability(subjects):
    return {
        capability: [aspect for kinds in subjects for aspect in kinds.get(capability, [])]
        for capability in ["format", "lint"]
    }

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
                "a list that lacks the member of an optional tool is reported",
                _uncovered("avro", [_own("avro"), _own("text")]),
                ["avro:format:prettier:avro"],
            ),
            expect_equal(
                "the conformance subjects run every format and lint shard of their languages",
                [gap for lang in QUALITY_ASPECTS for gap in _untested(lang, _aspects_by_capability(QUALITY_ASPECTS.values()))],
                [],
            ),
            expect_equal(
                "a conformance subject that lacks the second lint shard is reported",
                _untested("javascript", _aspects_by_capability([{
                    "format": QUALITY_ASPECTS["javascript"]["format"],
                    "lint": [aspect for aspect in QUALITY_ASPECTS["javascript"]["lint"] if aspect != SHARD_ASPECTS["real_js_stylelint_lint"]],
                }])),
                ["javascript:real_js_stylelint_lint"],
            ),
        ],
    )
