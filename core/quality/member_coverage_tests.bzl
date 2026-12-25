"""Tests that the members of a language run every tool its default policy selects."""

load("//core/modules:quality_members.bzl", "QUALITY_MEMBERS")
load("//core/quality/testdata:all_languages.bzl", "FAMILY_MEMBERS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//javascript/private/quality:prettier_redocly.bzl", _PRETTIER_REDOCLY_MEMBER = "MEMBER")
load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY")
load(":curated_defaults.bzl", "CURATED_DEFAULTS")
load(":families/core.bzl", "BIOME_MEMBER")
load(":families/protobuf.bzl", _PROTOBUF_MEMBER = "MEMBER")

visibility(["//core/quality/tests/all_languages"])

def _own(family):
    """Returns the member that the family's manifest row names."""
    return FAMILY_MEMBERS[QUALITY_MEMBERS[family]["bzl"]]

_SHARED = [BIOME_MEMBER, _own("core"), _own("text")]

_BORROWED = {
    "api_spec": _PRETTIER_REDOCLY_MEMBER,
    "core": _own("yaml"),
    "go_module": _own("go"),
    "graphql": _PRETTIER_REDOCLY_MEMBER,
    "html": _PRETTIER_REDOCLY_MEMBER,
    "objc": _own("cc"),
    "protobuf": _PROTOBUF_MEMBER,
}

def _members(family):
    """Lists the members that check the family's sources."""
    return [_own(family)] + _SHARED + ([_BORROWED[family]] if family in _BORROWED else [])

def _runs(member, capability, tool, class_id):
    """Reports whether a shard of the member runs the tool on the class for the capability."""
    shards = member.cfg.shards
    return class_id in member.cfg.tool_classes.get(tool, [class_id]) and any([
        shards[name]["capability"] == capability and tool in shards[name]["tools"]
        for name in (member.shards if member.shards != None else shards)
    ])

def _uncovered():
    """Lists each default tool and class of its family that no member of the family runs it on."""
    return [
        ":".join([family, capability, tool, class_id])
        for family, defaults in CURATED_DEFAULTS.items()
        for capability, tools in defaults.items()
        for tool in tools
        for class_id in REAL_ADAPTERS[tool].get(capability, [])
        if REAL_CLASS_TO_FAMILY[class_id] == family and
           not any([_runs(member, capability, tool, class_id) for member in _members(family)])
    ]

def member_coverage_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("the members of each language run every default tool of its sources", _uncovered(), []),
        ],
    )
