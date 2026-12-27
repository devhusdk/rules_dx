"""Gate: one tool writes each class for a concern."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":curated_defaults.bzl", "CURATED_DEFAULTS")
load(":overlaps.bzl", "overlap_rows", "owners")
load(":tool_defs.bzl", "NO_MARKERS", "row", "tool")
load(":tools.bzl", "TOOLS")

visibility(["//core/quality/tests"])

def _message(concern, class_id, ids):
    return "class %s, concern %s: owned by %s" % (class_id, concern, " and ".join(ids))

def _collisions(tools):
    """Maps each (concern/class, tool id) with a collides_with to the tool it names."""
    return {
        ("%s/%s" % (tool.concerns[record["capability"]], class_id), tool.id): record["collides_with"]
        for tool in tools
        for record in tool.support
        if "collides_with" in record
        for class_id in record["classes"]
    }

def catalog_problems(tools):
    """Returns the classes that more or less than one tool writes by default, and the collisions that name no such tool."""
    found = owners(tools)
    collisions = _collisions(tools)
    defaults = {key: [id for id in ids if (key, id) not in collisions] for key, ids in found.items()}
    problems = [_message(key.split("/")[0], key.split("/")[1], ids or ["no tool"]) for key, ids in sorted(defaults.items()) if len(ids) != 1]
    return problems + [
        "%s names %s, which does not write %s by default" % (id, other, key)
        for (key, id), other in sorted(collisions.items())
        if other not in defaults.get(key, [])
    ]

def family_problems(tools, defaults):
    """Returns the curated families that give one class two owners for a concern."""
    return [
        "family %s: %s" % (family, _message(concern, class_id, [first[0], second[0]]))
        for family, class_id, concern, first, second in overlap_rows(tools)
        if all([id in defaults.get(family, {}).get(capability, []) for id, capability in [first, second]])
    ]

def _fake(id, **adapters):
    return tool(id = id, adapters = adapters, suppressions = NO_MARKERS)

def _yields(id, other):
    return tool(
        id = id,
        suppressions = NO_MARKERS,
        adapters = {"format": ["json"]},
        support = [row(capability = "format", classes = ["json"], collides_with = other, family = "json", fix = "supported")],
    )

def _fixer(id, concerns = {}):
    return tool(
        id = id,
        suppressions = NO_MARKERS,
        adapters = {"lint": ["go"]},
        concerns = concerns,
        support = [row(capability = "lint", classes = ["go"], family = "go", fix = "supported")],
    )

def _checker(id):
    return tool(
        id = id,
        suppressions = NO_MARKERS,
        adapters = {"lint": ["go"]},
        support = [row(capability = "lint", classes = ["go"], family = "go", fix = "check_only")],
    )

def overlap_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("one tool writes each class for a concern by default", catalog_problems(TOOLS), []),
            expect_equal("curated families give each concern one owner per class", family_problems(TOOLS, CURATED_DEFAULTS), []),
            expect_equal(
                "a second formatter for a class names both tools",
                catalog_problems([_fake("fmt_a", format = ["json"]), _fake("fmt_b", format = ["json"])]),
                ["class json, concern format: owned by fmt_a and fmt_b"],
            ),
            expect_equal(
                "a second formatter that names the first does not overlap",
                catalog_problems([_fake("fmt_a", format = ["json"]), _yields("fmt_b", "fmt_a")]),
                [],
            ),
            expect_equal(
                "two formatters that name each other leave the class without one",
                catalog_problems([_yields("fmt_a", "fmt_b"), _yields("fmt_b", "fmt_a")]),
                [
                    "class json, concern format: owned by no tool",
                    "fmt_a names fmt_b, which does not write format/json by default",
                    "fmt_b names fmt_a, which does not write format/json by default",
                ],
            ),
            expect_equal(
                "a collision with a tool that does not write the class is reported",
                catalog_problems([_fake("fmt_a", format = ["toml"]), _yields("fmt_b", "fmt_a")]),
                ["fmt_b names fmt_a, which does not write format/json by default"],
            ),
            expect_equal(
                "a distinct concern does not overlap",
                catalog_problems([_fixer("lint_a"), _fixer("vet_a", concerns = {"lint": "vet"})]),
                [],
            ),
            expect_equal(
                "a linter that only checks does not overlap",
                catalog_problems([_checker("lint_a"), _checker("lint_b"), _fixer("lint_c"), _fake("lint_d", lint = ["go"])]),
                [],
            ),
            expect_equal(
                "selecting two writers for one concern fails the family",
                family_problems(
                    [_fixer("lint_a"), _fixer("lint_b")],
                    {"go": {"lint": ["lint_a", "lint_b"], "format": []}},
                ),
                ["family go: class go, concern lint: owned by lint_a and lint_b"],
            ),
        ],
    )
