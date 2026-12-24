"""The workspace settings: the tags of the dx module extension and the tools they select."""

load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "family_tools")
load(":curated_defaults.bzl", "CURATED_DEFAULTS")
load(":overlaps.bzl", "overlap_rows")
load(":sources.bzl", "CAPABILITIES")
load(":tools.bzl", "TOOLS")

visibility(["//core/..."])

DEFAULT = ["default"]

def _attr(kind, doc, required = False):
    return struct(doc = doc, kind = kind, required = required)

def _tools_attr(capability):
    return _attr("list", "The %s tools: a full list, or `+tool` and `-tool` edits of the default list. `[]` runs none." % capability)

TAGS = {
    "settings": struct(
        attrs = {
            "skip_tools": _attr("list", "Tools that no language runs."),
        },
        doc = "Settings of the whole workspace.",
    ),
    "tools": struct(
        attrs = {capability: _tools_attr(capability) for capability in CAPABILITIES} | {
            "disabled": _attr("flag", "Runs no quality tool on the language."),
            "language": _attr("text", "The language whose tools the tag selects.", required = True),
        },
        doc = "The quality tools of one language.",
    ),
}

CATALOG = struct(
    defaults = CURATED_DEFAULTS,
    overlaps = overlap_rows(),
    supported = {
        family: tools
        for family, tools in family_tools(REAL_ADAPTERS, REAL_CLASS_TO_FAMILY).items()
        if any(tools.values())
    },
    tools = sorted([tool.id for tool in TOOLS]),
)

def _tag_attr(row):
    if row.kind == "flag":
        return attr.bool(doc = row.doc)
    if row.kind == "list":
        return attr.string_list(default = DEFAULT, doc = row.doc)
    return attr.string(doc = row.doc, mandatory = row.required)

def settings_tag_classes():
    """Returns the tag classes of the dx module extension."""
    return {
        name: tag_class(attrs = {key: _tag_attr(row) for key, row in tag.attrs.items()}, doc = tag.doc)
        for name, tag in TAGS.items()
    }

def _choices(ids):
    if not ids:
        return "leave the list empty"
    return "choose from " + ", ".join(["`%s`" % id for id in ids])

def _pick(language, capability, entries, catalog):
    """Returns the tools one list selects and an error."""
    base = catalog.defaults.get(language, {}).get(capability, [])
    if entries == DEFAULT:
        return base, ""
    edits = [entry for entry in entries if entry.startswith("+") or entry.startswith("-")]
    if edits and len(edits) != len(entries):
        return [], "language `%s` mixes `+`/`-` entries with plain tool names in `%s`; use either a full list or only `+tool` and `-tool` entries" % (language, capability)
    supported = catalog.supported.get(language, {}).get(capability, [])
    picked = list(base) if edits else []
    for entry in entries:
        tool = entry[1:] if edits else entry
        if tool not in supported:
            return [], "language `%s` has no `%s` tool `%s`; %s" % (language, capability, tool, _choices(supported))
        if edits:
            picked = [kept for kept in picked if kept != tool]
        if not entry.startswith("-") and tool not in picked:
            picked.append(tool)
    return picked, ""

def _failure(error, tag):
    return struct(disabled = [], error = error, families = {}, tag = tag)

def _overlap_error(families, overlaps):
    for family, class_id, concern, first, second in overlaps:
        selected = families.get(family, {})
        if first[0] in selected.get(first[1], []) and second[0] in selected.get(second[1], []):
            return family, "language `%s` gives class `%s` two owners for `%s`: `%s` and `%s`; select one of them" % (family, class_id, concern, first[0], second[0])
    return None, ""

def resolve(tools, settings, catalog = CATALOG):
    """Returns the disabled languages and the tools of every other one, or the first error with the tag that caused it."""
    if len(settings) > 1:
        return _failure("the workspace has more than one `settings` tag; merge them into one", settings[1])
    skipped = []
    for tag in settings:
        skipped = [] if tag.skip_tools == DEFAULT else tag.skip_tools
        for tool in skipped:
            if tool not in catalog.tools:
                return _failure("`skip_tools` names the unknown tool `%s`; %s" % (tool, _choices(catalog.tools)), tag)
    languages = {id: True for id in catalog.defaults} | {id: True for id in catalog.supported}
    families = {
        family: {capability: entry.get(capability, []) for capability in CAPABILITIES}
        for family, entry in catalog.defaults.items()
    }
    tags = {}
    disabled = []
    for tag in tools:
        language = tag.language
        if language not in languages:
            return _failure("unknown language `%s`; %s" % (language, _choices(sorted(languages))), tag)
        if language in tags:
            return _failure("language `%s` has more than one `tools` tag; merge them into one" % language, tag)
        tags[language] = tag
        families[language] = {}
        for capability in CAPABILITIES:
            families[language][capability], error = _pick(language, capability, getattr(tag, capability), catalog)
            if error:
                return _failure(error, tag)
        if tag.disabled:
            disabled.append(language)
            families.pop(language)
    families = {
        family: {capability: [tool for tool in entry[capability] if tool not in skipped] for capability in CAPABILITIES}
        for family, entry in sorted(families.items())
    }
    family, error = _overlap_error(families, catalog.overlaps)
    if error:
        return _failure(error, tags.get(family))
    return struct(disabled = sorted(disabled), error = "", families = families, tag = None)

def customized_policy(selection, catalog = CATALOG):
    """Returns the part of a selection that differs from the curated defaults."""
    return {
        "disabled": selection.disabled,
        "families": {
            family: {capability: tools for capability, tools in entry.items() if tools}
            for family, entry in selection.families.items()
            if entry != catalog.defaults.get(family)
        },
    }
