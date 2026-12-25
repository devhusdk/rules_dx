"""The workspace settings: the tags of the dx module extension and the tools they select."""

load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "family_tools")
load(":curated_defaults.bzl", "CURATED_DEFAULTS")
load(":overlaps.bzl", "overlap_rows")
load(":sources.bzl", "CAPABILITIES")
load(":tools.bzl", "TOOLS")

visibility(["//core/..."])

DEFAULT = ["default"]

_HEADER_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"

_WANTED = {
    "flag": "`True` or `False`",
    "header": "an HTTP header name of letters, digits, `-` and `_`",
    "list": "a list of strings",
    "paths": "a list of paths from the workspace root, with a `/` at the end of a folder",
    "percent": "a whole number from 0 to 100",
    "targets": "a list of targets written as `//package:name`",
    "text": "a string",
}

def _attr(kind, doc, required = False, choices = []):
    wanted = " or ".join(["`%s`" % choice for choice in choices]) or _WANTED[kind]
    return struct(choices = choices, doc = doc, kind = kind, required = required, wanted = wanted)

def _tools_attr(capability):
    return _attr("list", "The %s tools: a full list, or `+tool` and `-tool` edits of the default list. `[]` runs none." % capability)

TAGS = {
    "settings": struct(
        attrs = {
            "allowed_large_files": _attr("paths", "Files over the size limit that `dx check` accepts. An entry that ends in `/` covers a folder."),
            "cache_key_header": _attr("header", "The request header that carries the key of the remote cache."),
            "commits": _attr("choice", "The commit message style that `dx check` requires.", choices = ["conventional"]),
            "coverage_min": _attr("percent", "The lowest line coverage that passes. `0` sets no minimum."),
            "coverage_min_changed_lines": _attr("percent", "The lowest line coverage of the changed lines that passes. `0` sets no minimum."),
            "generate_targets": _attr("targets", "Targets that `dx generate --apply` runs, in this order."),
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
    if row.kind in ["paths", "targets"]:
        return attr.string_list(doc = row.doc)
    if row.kind == "percent":
        return attr.int(doc = row.doc)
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

def _is_plain_path(path):
    return "\\" not in path and not [part for part in path.split("/") if part in ["", ".", "..", "..."]]

def _is_target(label):
    package, colon, name = label.removeprefix("//").partition(":")
    return (
        label.startswith("//") and
        not [char for char in label.elems() if char.isspace()] and
        colon and
        name not in ["*", "all", "all-targets"] and
        ":" not in name and
        _is_plain_path(name) and
        (not package or _is_plain_path(package))
    )

def _misfits(row, value):
    """Returns the parts of a value that the setting does not allow."""
    if row.kind == "percent":
        return [] if value >= 0 and value <= 100 else [value]
    if row.kind == "choice":
        return [] if value in [""] + row.choices else [value]
    if row.kind == "header":
        return [value] if [char for char in value.elems() if char not in _HEADER_CHARS] else []
    if row.kind == "paths":
        return [path for path in value if not _is_plain_path(path.removesuffix("/"))]
    if row.kind == "targets":
        return [target for target in value if not _is_target(target)]
    return []

def _value_error(tag):
    for key, row in sorted(TAGS["settings"].attrs.items()):
        for misfit in _misfits(row, getattr(tag, key)):
            return "`%s` of `dx.settings` must be %s, not `%s`" % (key, row.wanted, misfit)
    return ""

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

def _failure(error, *tags):
    return struct(disabled = [], error = error, families = {}, tags = list(tags))

def _overlap_error(families, overlaps):
    for family, class_id, concern, first, second in overlaps:
        selected = families.get(family, {})
        if first[0] in selected.get(first[1], []) and second[0] in selected.get(second[1], []):
            return family, "language `%s` gives class `%s` two owners for `%s`: `%s` and `%s`; select one of them" % (family, class_id, concern, first[0], second[0])
    return None, ""

def resolve(tools, settings, catalog = CATALOG):
    """Returns the disabled languages and the tools of every other one, or the first error with the tags that caused it."""
    if len(settings) > 1:
        return _failure("the workspace has more than one `settings` tag; merge them into one", settings[0], settings[1])
    skipped = []
    for tag in settings:
        error = _value_error(tag)
        if error:
            return _failure(error, tag)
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
            return _failure("language `%s` has more than one `tools` tag; merge them into one" % language, tags[language], tag)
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
        return _failure(error, *([tags[family]] if family in tags else []))
    return struct(disabled = sorted(disabled), error = "", families = families, tags = [])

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
