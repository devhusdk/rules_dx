"""Tests that the members of a language run every tool a policy can select for its sources."""

load("//bicep/private/quality:checks.bzl", "BICEP_MEMBERS")
load("//cc/private/quality:cc.bzl", "C_MEMBER")
load("//core/modules:quality_members.bzl", "QUALITY_MEMBERS")
load("//core/quality/testdata:all_languages.bzl", "FAMILY_MEMBERS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//go/private/quality:checks.bzl", "GO_AND_C_MEMBERS", "GO_MEMBERS")
load("//javascript/private/quality:prettier_redocly.bzl", _PRETTIER_REDOCLY_MEMBER = "MEMBER")
load("//julia/private/quality:checks.bzl", "JULIA_MEMBERS")
load("//kubernetes/private/quality:checks.bzl", "KUBERNETES_MEMBERS")
load("//lua/private/quality:checks.bzl", "LUA_MEMBERS")
load("//perl/private/quality:checks.bzl", "PERL_MEMBERS")
load("//php/private/quality:checks.bzl", "PHP_MEMBERS")
load("//powershell/private/quality:checks.bzl", "POWERSHELL_MEMBERS")
load("//python/private/quality:checks.bzl", "PYTHON_MEMBERS")
load("//ruby/private/quality:checks.bzl", "RUBY_MEMBERS")
load("//sql/private/quality:checks.bzl", "SQL_MEMBERS")
load("//terraform/private/quality:checks.bzl", "TERRAFORM_MEMBERS")
load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY")
load(":families/core.bzl", "ASCIIDOCTOR_MEMBER", "BIOME_MEMBER", "DOCSTRFMT_MEMBER", "VALE_MEMBER")
load(":families/protobuf.bzl", _PROTOBUF_MEMBER = "MEMBER")

visibility(["//core/quality/tests/all_languages"])

def _own(family):
    """Returns the member that the family's manifest row names."""
    return FAMILY_MEMBERS[QUALITY_MEMBERS[family]["bzl"]]

_SHARED = [BIOME_MEMBER, _own("core"), _own("text")]

_BORROWED = {
    "api_spec": [_PRETTIER_REDOCLY_MEMBER],
    "asciidoc": [ASCIIDOCTOR_MEMBER, VALE_MEMBER],
    "avro": [_PRETTIER_REDOCLY_MEMBER],
    "cloudformation": [_PRETTIER_REDOCLY_MEMBER],
    "core": [_own("yaml")],
    "css": [_own("javascript")],
    "dockerfile": [_PRETTIER_REDOCLY_MEMBER],
    "gherkin": [_own("javascript")],
    "go_module": [_own("go")],
    "graphql": [_own("javascript")],
    "helm": [_PRETTIER_REDOCLY_MEMBER],
    "html": [_PRETTIER_REDOCLY_MEMBER],
    "json": [_PRETTIER_REDOCLY_MEMBER],
    "jupyter": [_own("python")],
    "kubernetes": [_own("yaml")],
    "markdown": [_PRETTIER_REDOCLY_MEMBER, VALE_MEMBER],
    "objc": [_own("cc")],
    "php": [_PRETTIER_REDOCLY_MEMBER],
    "pkl": [_own("java")],
    "protobuf": [_PROTOBUF_MEMBER],
    "rst": [DOCSTRFMT_MEMBER, VALE_MEMBER],
    "xml": [_PRETTIER_REDOCLY_MEMBER],
}

_MEMBERS = {
    family: [_own(family)] + _SHARED + _BORROWED.get(family, [])
    for family in REAL_CLASS_TO_FAMILY.values()
}

_CHECKED = [
    ("bicep", BICEP_MEMBERS),
    ("cc", GO_AND_C_MEMBERS),
    ("go", GO_AND_C_MEMBERS),
    ("go", GO_MEMBERS),
    ("julia", JULIA_MEMBERS),
    ("kubernetes", KUBERNETES_MEMBERS),
    ("lua", LUA_MEMBERS),
    ("perl", PERL_MEMBERS),
    ("php", PHP_MEMBERS),
    ("powershell", POWERSHELL_MEMBERS),
    ("python", PYTHON_MEMBERS),
    ("ruby", RUBY_MEMBERS),
    ("sql", SQL_MEMBERS),
    ("terraform", TERRAFORM_MEMBERS),
]

def _shards(member):
    """Returns the shards that the member runs."""
    return [member.cfg.shards[name] for name in (member.shards if member.shards != None else member.cfg.shards)]

def _runs(member, capability, tool, class_id):
    """Reports whether a shard of the member runs the tool on the class for the capability."""
    return class_id in member.cfg.tool_classes.get(tool, [class_id]) and any([
        shard["capability"] == capability and tool in shard["tools"]
        for shard in _shards(member)
    ])

def _uncovered(family, members):
    """Lists each tool and class of the family that a policy can select but none of the members runs."""
    return [
        ":".join([family, capability, tool, class_id])
        for tool, capabilities in REAL_ADAPTERS.items()
        for capability, classes in capabilities.items()
        for class_id in classes
        if REAL_CLASS_TO_FAMILY[class_id] == family and not any([_runs(member, capability, tool, class_id) for member in members])
    ]

def _unneeded(family, members):
    """Lists the tools of the members that run on no class of the family."""
    loaded = {tool: True for member in members for shard in _shards(member) for tool in shard["tools"]}
    return sorted([
        tool
        for tool in loaded
        if not any([REAL_CLASS_TO_FAMILY[class_id] == family for classes in REAL_ADAPTERS[tool].values() for class_id in classes])
    ])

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
                "the checks of the macros run every tool of their sources",
                [gap for family, members in _CHECKED for gap in _uncovered(family, members)],
                [],
            ),
            expect_equal(
                "the C tools of the Go macros load no tool of another language",
                _unneeded("cc", [C_MEMBER]),
                [],
            ),
            expect_equal(
                "the checks of kubernetes_library load no tool of another language",
                _unneeded("kubernetes", [member for member in KUBERNETES_MEMBERS if member != _own("text")]),
                [],
            ),
            expect_equal(
                "a tool that no source of the family needs is reported",
                _unneeded("cc", [_own("cc")]),
                sorted([tool for tool in _own("cc").cfg.tools if tool not in C_MEMBER.cfg.tools]),
            ),
            expect_equal(
                "a list that lacks the member of an optional tool is reported",
                _uncovered("avro", [_own("avro"), _own("text")]),
                ["avro:format:prettier:avro"],
            ),
        ],
    )
