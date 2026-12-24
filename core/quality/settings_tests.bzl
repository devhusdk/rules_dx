"""Unit tests of what the tags of the dx module extension select."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":settings.bzl", "customized_policy", "resolve")
load(":settings_cases.bzl", "settings", "tools")

visibility(["//core/quality/tests"])

_CATALOG = struct(
    defaults = {
        "go": {"format": ["gofmt"], "lint": ["golint", "typos"], "typecheck": []},
        "web": {"format": ["prettier"], "lint": ["eslint"], "typecheck": ["tsc"]},
    },
    overlaps = [("web", "js", "lint", ("biome", "lint"), ("eslint", "lint"))],
    supported = {
        "go": {"format": ["gofmt"], "lint": ["golint", "typos"], "typecheck": []},
        "lua": {"format": ["stylua"], "lint": [], "typecheck": []},
        "web": {"format": ["prettier"], "lint": ["biome", "eslint"], "typecheck": ["tsc"]},
    },
    tools = ["biome", "eslint", "gofmt", "golint", "prettier", "stylua", "tsc", "typos"],
)

_POLICIES = {
    "a disabled language": ([tools(language = "web", disabled = True)], [], {"disabled": ["web"], "families": {}}),
    "a full list, each tool once": ([tools(language = "go", lint = ["typos", "typos"])], [], {"disabled": [], "families": {"go": {"format": ["gofmt"], "lint": ["typos"]}}}),
    "a language named with its defaults": ([tools(language = "go")], [], {"disabled": [], "families": {}}),
    "a skipped tool": ([], [settings(skip_tools = ["typos"])], {"disabled": [], "families": {"go": {"format": ["gofmt"], "lint": ["golint"]}}}),
    "an added and a removed tool": ([tools(language = "web", lint = ["+biome", "-eslint"])], [], {"disabled": [], "families": {"web": {"format": ["prettier"], "lint": ["biome"], "typecheck": ["tsc"]}}}),
    "an empty list": ([tools(language = "web", typecheck = [])], [], {"disabled": [], "families": {"web": {"format": ["prettier"], "lint": ["eslint"]}}}),
    "an opt-in language": ([tools(language = "lua", format = ["stylua"])], [], {"disabled": [], "families": {"lua": {"format": ["stylua"]}}}),
    "an opt-in language without tools": ([tools(language = "lua")], [], {"disabled": [], "families": {"lua": {}}}),
    "no tag": ([], [], {"disabled": [], "families": {}}),
}

_ERRORS = {
    "a mixed list": ([tools(language = "go", lint = ["+typos", "golint"])], [], "language `go` mixes `+`/`-` entries with plain tool names in `lint`; use either a full list or only `+tool` and `-tool` entries"),
    "a second settings tag": ([], [settings(), settings(skip_tools = ["typos"])], "the workspace has more than one `settings` tag; merge them into one"),
    "a second tag of a language": ([tools(language = "go"), tools(language = "go", lint = [])], [], "language `go` has more than one `tools` tag; merge them into one"),
    "a setting out of range": ([], [settings(coverage_min = -1)], "`coverage_min` of `dx.settings` must be a whole number from 0 to 100, not `-1`"),
    "a setting with an unknown choice": ([], [settings(commits = "angular")], "`commits` of `dx.settings` must be `conventional`, not `angular`"),
    "a tool of no language": ([], [settings(skip_tools = ["nope"])], "`skip_tools` names the unknown tool `nope`; choose from `biome`, `eslint`, `gofmt`, `golint`, `prettier`, `stylua`, `tsc`, `typos`"),
    "a tool the language lacks": ([tools(language = "web", lint = ["-golint"])], [], "language `web` has no `lint` tool `golint`; choose from `biome`, `eslint`"),
    "a tool where the language has none": ([tools(language = "lua", lint = ["typos"])], [], "language `lua` has no `lint` tool `typos`; leave the list empty"),
    "an unknown language": ([tools(language = "goo")], [], "unknown language `goo`; choose from `go`, `lua`, `web`"),
    "two owners of a concern": ([tools(language = "web", lint = ["+biome"])], [], "language `web` gives class `js` two owners for `lint`: `biome` and `eslint`; select one of them"),
}

def settings_unit_tests(name):
    """Declares the checks of the settings rules."""
    checks = []
    for case, (tool_tags, settings_tags, policy) in _POLICIES.items():
        checks.append(expect_equal(case, customized_policy(resolve(tool_tags, settings_tags, _CATALOG), _CATALOG), policy))
    for case, (tool_tags, settings_tags, error) in _ERRORS.items():
        found = resolve(tool_tags, settings_tags, _CATALOG)
        checks.append(expect_equal(case, [found.error, found.tag], [error, (tool_tags + settings_tags)[-1]]))
    starlark_test(
        name = name,
        checks = checks,
        mode = "unit",
    )
