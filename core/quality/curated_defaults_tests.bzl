"""Unit tests for the curated defaults."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY")
load(":curated_defaults.bzl", "CURATED_DEFAULTS", "NO_LINTER", "default_tools", "off_rows")
load(":tool_config_docs.bzl", "default_tools_table", "off_tools_list", "tool_config_table")
load(":tool_defs.bzl", "NO_MARKERS", "row", "tool")
load(":tools.bzl", "TOOLS")

visibility(["//core/quality/tests"])

def _families():
    found = {family: True for family in CURATED_DEFAULTS}
    for tool in TOOLS:
        for classes in tool.adapters.values():
            for class_id in classes:
                found[REAL_CLASS_TO_FAMILY[class_id]] = True
    return sorted(found.keys())

def _without_linter():
    """Returns the families with no default linter besides typos."""
    return [
        family
        for family in _families()
        if not [tool for tool in CURATED_DEFAULTS.get(family, {"lint": []})["lint"] if tool != "typos"]
    ]

def _formatter(id, **off):
    return tool(
        id = id,
        suppressions = NO_MARKERS,
        adapters = {"format": ["c", "toml"], "lint": ["toml"]},
        support = [
            row(capability = "format", classes = ["c"], family = "cc", fix = "supported"),
            row(capability = "format", classes = ["toml"], family = "toml", fix = "supported", **off),
            row(capability = "lint", classes = ["toml"], family = "toml", fix = "check_only"),
        ],
    )

def _off_without_collision(tools):
    """Returns the tool, capability and family of each row that is off without the tool it collides with."""
    return [
        (record["tool"], record["capability"], record["family"])
        for record in off_rows(tools)
        if "collides_with" not in record
    ]

def _unread_overrides(table):
    cells = [[cell.strip() for cell in line.split("|")[1:-1]] for line in table[2:]]
    return [
        (row[0], written)
        for row in cells
        for written in row[3].split(", ")
        if written != "none" and written not in row[1].split(", ")
    ]

def _unnamed_defaults(table):
    rows = {line.split("|")[1].strip(): line for line in table[2:]}
    return [
        (family, tool)
        for family, entry in CURATED_DEFAULTS.items()
        for tool in entry["format"] + entry["lint"] + entry["typecheck"]
        if "`%s`" % tool not in rows.get("`%s`" % family, "")
    ]

def curated_defaults_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "each family with no default linter besides typos, and no other, says why in no_linter",
                _without_linter(),
                sorted(NO_LINTER),
            ),
            expect_equal(
                "a tool runs by default for every class it has an adapter for, except where a row says why it is off",
                default_tools(
                    [_formatter("a"), _formatter("b", collides_with = "a"), _formatter("d", off = "It is broken.")],
                    {"c": "cc", "go": "go", "toml": "toml"},
                ),
                {
                    "cc": {"format": ["a", "b", "d"], "lint": [], "typecheck": []},
                    "toml": {"format": ["a"], "lint": ["a", "b", "d"], "typecheck": []},
                },
            ),
            expect_equal(
                "a tool that is off without a tool it collides with is found",
                _off_without_collision([_formatter("a"), _formatter("b", collides_with = "a"), _formatter("d", off = "It is broken.")]),
                [("d", "format", "toml")],
            ),
            expect_equal(
                "every tool runs by default or names the tool it collides with",
                _off_without_collision(TOOLS),
                [],
            ),
            expect_equal(
                "the list of tools that are off names the family, the capability and the reason",
                off_tools_list([_formatter("a"), _formatter("b", collides_with = "a"), _formatter("d", off = "It is broken.")]),
                [
                    "- `b`, format of `toml`: `a` writes the same files.",
                    "- `d`, format of `toml`: It is broken.",
                ],
            ),
            expect_equal(
                "dx config override writes only files that the config table lists as read",
                _unread_overrides(tool_config_table()),
                [],
            ),
            expect_equal(
                "the default tools table has one row per curated family",
                len(default_tools_table()),
                2 + len(CURATED_DEFAULTS),
            ),
            expect_equal(
                "the default tools table names every default tool in the row of its family",
                _unnamed_defaults(default_tools_table()),
                [],
            ),
        ],
    )
