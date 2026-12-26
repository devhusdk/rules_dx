"""Settings that Bazel and dx must read alike, with what Bazel reads."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load(":settings.bzl", "CATALOG", "DEFAULT", "TAGS", "resolve")

visibility(["//cli/settings", "//core/quality"])

_UNSET = {
    "choice": "",
    "header": "",
    "list": DEFAULT,
    "paths": [],
    "percent": 0,
    "targets": [],
    "text": "",
}

def _tag(name):
    def make(**attrs):
        unset = {key: _UNSET[row.kind] for key, row in TAGS[name].attrs.items()}
        return struct(tag = name, written = attrs, **(unset | attrs))

    return make

settings = _tag("settings")

tools = _tag("tools")

_MISFITS = {
    "allowed_large_files": [[""], ["/"], ["/data/"], ["./data"], ["data//model.bin"], ["ok", "../data"], ["data\\model.bin"]],
    "cache_key_header": ["x key", "x-key:"],
    "commits": ["angular"],
    "coverage_min": [101],
    "coverage_min_changed_lines": [1000],
    "generate_targets": [
        ["//ok:ok", target]
        for target in ["", "//a", "//a:", ":a", "a:b", "//a:all", "//a:*", "//a:all-targets", "//a/...:b", "//a:b:c", "//a//b:c", "//a:../b", "//a:b c", "@a//b:c"]
    ],
}

_CASES = {
    "a default list": [tools(language = "python", lint = DEFAULT)],
    "a language without tools": [tools(language = "go", lint = [], format = [], typecheck = []), tools(language = "rust", lint = ["typos"])],
    "a full list with a repeated tool": [tools(language = "rust", lint = ["clippy", "clippy"])],
    "a language named without tools": [tools(language = "css"), tools(language = "python")],
    "a list for another capability": [tools(language = "rust", lint = ["rustfmt"])],
    "a mixed list": [tools(language = "python", lint = ["+pydoclint", "typos"])],
    "a second settings tag": [settings(), settings(skip_tools = ["typos"])],
    "a second tag of a language": [tools(language = "go"), tools(language = "go", lint = [])],
    "a skipped tool": [settings(skip_tools = ["typos"]), tools(language = "python", lint = ["ruff", "typos"])],
    "a skipped tool ends an overlap": [settings(skip_tools = ["taplo"]), tools(language = "toml", format = ["taplo", "tombi"])],
    "an empty list": [tools(language = "python", typecheck = [])],
    "an opt-in language": [tools(language = "lua", format = ["stylua"])],
    "an unknown added tool": [tools(language = "rust", format = ["+rustfmtt"])],
    "an unknown language": [tools(language = "go"), tools(language = "pythn", lint = [])],
    "an unknown removed tool": [tools(language = "rust", lint = ["-yamllint"])],
    "an unknown skipped tool": [settings(skip_tools = ["nope"]), tools(language = "pythn")],
    "added and removed tools": [tools(language = "python", lint = ["+pydoclint", "-ruff"])],
    "every other setting": [settings(
        allowed_large_files = ["data/model one.bin", "vendor/"],
        cache_key_header = "x-Some_key-1",
        commits = "conventional",
        coverage_min = 100,
        coverage_min_changed_lines = 1,
        generate_targets = ["//:root", "//tools/gen:out/file.txt"],
    )],
    "no tag": [],
    "no tool of a capability": [tools(language = "erlang", lint = ["-dialyzer"])],
    "two linters of a class": [tools(language = "javascript", lint = ["biome", "eslint"])],
    "two owners of a concern": [tools(language = "go"), tools(language = "toml", format = ["taplo", "tombi"])],
}

def _misfits():
    return {
        "`%s` as %r" % (key, value): [tools(language = "go"), settings(**{key: value})]
        for key, values in _MISFITS.items()
        for value in values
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
    for name, tags in (_CASES | _every_tool() | _misfits()).items():
        lines = ["dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")"]
        for tag in tags:
            lines.append("dx.%s(%s)" % (tag.tag, ", ".join(["%s = %r" % item for item in tag.written.items()])))
        found = resolve(
            [tag for tag in tags if tag.tag == "tools"],
            [tag for tag in tags if tag.tag == "settings"],
        )
        workspace = ([tag for tag in tags if tag.tag == "settings"] or [settings()])[0]
        blamed = [i for i, tag in enumerate(tags) if tag in found.tags]
        rows.append({
            "error": found.error,
            "families": {family: entry for family, entry in found.families.items() if entry != defaults.get(family)},
            "line": blamed[-1] + 2 if blamed else None,
            "name": name,
            "named": sorted({tag.language: True for tag in tags if tag.tag == "tools"}),
            "settings": {key: getattr(workspace, key) for key in TAGS["settings"].attrs if key != "skip_tools"},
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
