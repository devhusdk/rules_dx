"""Settings that Bazel and dx must read alike, with what Bazel reads."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load(":settings.bzl", "CATALOG", "DEFAULT", "TAGS", "resolve")

visibility(["//cli/settings", "//core/quality"])

_UNSET = {"flag": False, "list": DEFAULT, "text": ""}

def _tag(name):
    def make(**attrs):
        unset = {key: _UNSET[row.kind] for key, row in TAGS[name].attrs.items()}
        return struct(tag = name, written = attrs, **(unset | attrs))

    return make

settings = _tag("settings")

tools = _tag("tools")

_CASES = {
    "a default list": [tools(language = "python", lint = DEFAULT)],
    "a disabled language": [tools(language = "go", disabled = True), tools(language = "rust", lint = ["typos"])],
    "a full list with a repeated tool": [tools(language = "rust", lint = ["clippy", "clippy"])],
    "a language named without tools": [tools(language = "css"), tools(language = "python")],
    "a list for another capability": [tools(language = "rust", lint = ["rustfmt"])],
    "a mixed list": [tools(language = "python", lint = ["+pydoclint", "typos"])],
    "a second settings tag": [settings(), settings(skip_tools = ["typos"])],
    "a second tag of a language": [tools(language = "go"), tools(language = "go", lint = [])],
    "a skipped tool": [settings(skip_tools = ["typos"]), tools(language = "python", lint = ["ruff", "typos"])],
    "a skipped tool ends an overlap": [settings(skip_tools = ["biome"]), tools(language = "javascript", lint = ["eslint", "biome"])],
    "an empty list": [tools(language = "python", typecheck = [])],
    "an opt-in language": [tools(language = "lua", format = ["stylua"])],
    "an unknown added tool": [tools(language = "rust", format = ["+rustfmtt"])],
    "an unknown language": [tools(language = "go"), tools(language = "pythn", disabled = True)],
    "an unknown removed tool": [tools(language = "rust", lint = ["-yamllint"])],
    "an unknown skipped tool": [settings(skip_tools = ["nope"]), tools(language = "pythn")],
    "added and removed tools": [tools(language = "python", lint = ["+pydoclint", "-ruff"])],
    "no tag": [],
    "no tool of a capability": [tools(language = "erlang", lint = ["-dialyzer"])],
    "two owners of a concern": [tools(language = "go"), tools(language = "javascript", lint = ["eslint", "biome"])],
}

def _every_tool():
    return {
        "every tool of %s %s, %s" % (family, capability, sign or "listed"): [
            tools(language = family, **{capability: [sign + tool]}),
        ]
        for family, entry in CATALOG.supported.items()
        for capability, ids in entry.items()
        for tool in ids
        for sign in ["", "-"]
    }

def settings_cases():
    """Returns the default tools and one row per case: its MODULE.bazel text, and what it changes in them or the error and its line."""
    defaults = resolve([], []).families
    rows = []
    for name, tags in (_CASES | _every_tool()).items():
        lines = ["dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")"]
        for tag in tags:
            lines.append("dx.%s(%s)" % (tag.tag, ", ".join(["%s = %r" % item for item in tag.written.items()])))
        found = resolve(
            [tag for tag in tags if tag.tag == "tools"],
            [tag for tag in tags if tag.tag == "settings"],
        )
        blamed = [i for i, tag in enumerate(tags) if found.tag == tag]
        rows.append({
            "disabled": found.disabled,
            "error": found.error,
            "families": {family: entry for family, entry in found.families.items() if entry != defaults.get(family)},
            "line": blamed[-1] + 2 if blamed else None,
            "name": name,
            "named": sorted({tag.language: True for tag in tags if tag.tag == "tools"}),
            "text": "\n".join(lines) + "\n",
        })
    return {"cases": rows, "defaults": defaults}

def settings_cases_json(name, out):
    """Declares the cases as a JSON build output."""
    write_file(
        name = name,
        out = out,
        content = [json.encode_indent(settings_cases()), ""],
    )
