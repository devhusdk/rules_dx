"""Renders the ast-grep rule pack: one rule per tool and language that finds the tool's suppression markers."""

load("//core/quality:suppression_markers.bzl", "GUARDED_TOOLS", "parsed_languages", "suppression_message", "suppression_rule")

visibility("private")

_KINDS = {
    "c": ["comment", "preproc_call"],
    "cpp": ["comment", "preproc_call"],
    "csharp": ["attribute", "comment", "preproc_pragma"],
    "elixir": ["comment", "unary_operator"],
    "haskell": ["comment", "haddock", "pragma"],
    "java": ["annotation", "block_comment", "line_comment", "marker_annotation"],
    "kotlin": ["annotation", "file_annotation", "line_comment", "multiline_comment"],
    "scala": ["annotation", "block_comment", "comment"],
    "swift": ["comment", "multiline_comment"],
}

_REGEX_SPECIAL = "\\.+*?()|[]{}^$"

_PLAIN_UNSAFE = [": ", " #", "'", "\""]

def _regex(marker):
    escaped = "".join(["\\" + c if c in _REGEX_SPECIAL else c for c in marker.elems()]).replace(" ", " +")
    if marker.startswith("@"):
        return "^@([A-Za-z_.]+[.])?" + escaped[1:]
    if marker.startswith("#"):
        return "^# *" + escaped[1:]
    if marker.startswith("-"):
        return "^" + escaped
    return escaped

def _yaml(text):
    if text[0] in "-?:,[]{}#&*!|>'\"%@` " or text[-1] in " :" or [s for s in _PLAIN_UNSAFE if s in text]:
        return json.encode(text)
    return text

def _kinds(language):
    kinds = _KINDS.get(language, ["comment"])
    if len(kinds) == 1:
        return ["  kind: " + kinds[0]]
    return ["  any:"] + ["    - kind: " + kind for kind in kinds]

def _rule(tool, language):
    return [
        "---",
        "id: " + suppression_rule(tool),
        "language: " + language,
        "message: " + _yaml(suppression_message(tool)),
        "rule:",
    ] + _kinds(language) + [
        "  regex: " + _yaml("|".join([_regex(m) for m in tool.suppressions.markers])),
        "severity: error",
    ]

def ast_grep_pack():
    """Returns the lines of the rule pack."""
    return [
        line
        for tool in GUARDED_TOOLS
        for language in parsed_languages(tool.suppressions.suffixes)
        for line in _rule(tool, language)
    ]
