"""Renders the ast-grep rule pack: one rule per tool and language that finds the tool's suppression comments."""

load("//core/quality:tools.bzl", "TOOLS")

visibility("private")

_LANGUAGES = {
    ".cjs": "javascript",
    ".css": "css",
    ".cts": "typescript",
    ".js": "javascript",
    ".json": "json",
    ".jsx": "javascript",
    ".mjs": "javascript",
    ".mts": "typescript",
    ".py": "python",
    ".pyi": "python",
    ".rb": "ruby",
    ".scss": "css",
    ".ts": "typescript",
    ".tsx": "tsx",
}

_UNPARSED = [".astro", ".jsonc", ".less", ".rake", ".svelte", ".vue"]

_REGEX_SPECIAL = "\\.+*?()|[]{}^$"

_PLAIN_UNSAFE = [": ", " #", "'", "\""]

def _regex(marker):
    return "".join(["\\" + c if c in _REGEX_SPECIAL else c for c in marker.elems()])

def _plain(text):
    if not text or text[0] in "-?:,[]{}#&*!|>'\"%@`" or text.strip() != text or [s for s in _PLAIN_UNSAFE if s in text]:
        fail("ast-grep pack: %r needs quoting; reword it" % text)
    return text

def _languages(tool):
    found = {}
    for ext in tool.config.suppression_extensions:
        if ext in _LANGUAGES:
            found[_LANGUAGES[ext]] = True
        elif ext not in _UNPARSED:
            fail("ast-grep pack: %s lists %s; add it to _LANGUAGES or _UNPARSED" % (tool.id, ext))
    return sorted(found.keys())

def _rule(tool, language):
    markers = tool.config.suppressions
    return [
        "---",
        "id: %s_suppression" % tool.id,
        "language: %s" % language,
        "message: %s" % _plain("%s suppresses %s. Fix the cause instead." % (" or ".join(markers), tool.id)),
        "rule:",
        "  kind: comment",
        "  regex: %s" % _plain("|".join([_regex(m) for m in markers])),
        "severity: error",
    ]

def ast_grep_pack():
    """Returns the lines of the rule pack."""
    lines = []
    for tool in TOOLS:
        if tool.config.suppressions:
            for language in _languages(tool):
                lines.extend(_rule(tool, language))
    return lines
