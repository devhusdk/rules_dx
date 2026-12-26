"""Gate: one tool writes each class for a concern."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":curated_defaults.bzl", "CURATED_DEFAULTS")
load(":overlaps.bzl", "overlap_rows", "owners")
load(":tool_defs.bzl", "NO_MARKERS", "row", "tool")
load(":tools.bzl", "TOOLS")

visibility(["//core/quality/tests"])

EXPECTED_ALTERNATIVES = {
    "format/toml": ["taplo", "tombi"],
}

def _message(concern, class_id, ids):
    return "class %s, concern %s: owned by %s" % (class_id, concern, " and ".join(ids))

def catalog_problems(tools, expected):
    """Returns the catalog overlaps that are not in the expected-alternatives table."""
    found = owners(tools)
    problems = [_message(key.split("/")[0], key.split("/")[1], ids) for key, ids in sorted(found.items()) if expected.get(key) != ids]
    problems += ["expected alternatives %s are no longer an overlap" % key for key in sorted(expected) if key not in found]
    return problems

def family_problems(tools, defaults):
    """Returns the curated families that give one class two owners for a concern."""
    return [
        "family %s: %s" % (family, _message(concern, class_id, [first[0], second[0]]))
        for family, class_id, concern, first, second in overlap_rows(tools)
        if all([id in defaults.get(family, {}).get(capability, []) for id, capability in [first, second]])
    ]

def _fake(id, **adapters):
    return tool(id = id, adapters = adapters, suppressions = NO_MARKERS)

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
            expect_equal("catalog overlaps are the expected alternatives", catalog_problems(TOOLS, EXPECTED_ALTERNATIVES), []),
            expect_equal("curated families give each concern one owner per class", family_problems(TOOLS, CURATED_DEFAULTS), []),
            expect_equal(
                "a second formatter for a class names both tools",
                catalog_problems([_fake("fmt_a", format = ["json"]), _fake("fmt_b", format = ["json"])], {}),
                ["class json, concern format: owned by fmt_a and fmt_b"],
            ),
            expect_equal(
                "a distinct concern does not overlap",
                catalog_problems([_fixer("lint_a"), _fixer("vet_a", concerns = {"lint": "vet"})], {}),
                [],
            ),
            expect_equal(
                "a linter that only checks does not overlap",
                catalog_problems([_checker("lint_a"), _checker("lint_b"), _fixer("lint_c"), _fake("lint_d", lint = ["go"])], {}),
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
