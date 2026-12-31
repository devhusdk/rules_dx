"""Where ast_grep looks for the suppression markers of each tool: a syntax rule for a file type ast-grep parses, the text guard for every other one."""

load(":tools.bzl", "TOOLS")

visibility(["//core/quality/..."])

_LANGUAGES = {
    ".bash": "bash",
    ".bats": "bash",
    ".bazel": "python",
    ".bzl": "python",
    ".c": "c",
    ".cc": "cpp",
    ".cjs": "javascript",
    ".cpp": "cpp",
    ".cs": "csharp",
    ".css": "css",
    ".cts": "typescript",
    ".cu": "cpp",
    ".cxx": "cpp",
    ".ex": "elixir",
    ".exs": "elixir",
    ".h": "c",
    ".hh": "cpp",
    ".hpp": "cpp",
    ".hs": "haskell",
    ".java": "java",
    ".js": "javascript",
    ".json": "json",
    ".jsx": "javascript",
    ".kt": "kotlin",
    ".kts": "kotlin",
    ".lua": "lua",
    ".mjs": "javascript",
    ".mts": "typescript",
    ".nix": "nix",
    ".php": "php",
    ".py": "python",
    ".pyi": "python",
    ".rb": "ruby",
    ".sc": "scala",
    ".scala": "scala",
    ".scss": "css",
    ".sh": "bash",
    ".swift": "swift",
    ".tf": "hcl",
    ".tfvars": "hcl",
    ".ts": "typescript",
    ".tsx": "tsx",
    ".yaml": "yaml",
    ".yml": "yaml",
    "BUILD": "python",
    "WORKSPACE": "python",
}

def parsed_languages(suffixes):
    """Returns the sorted ast-grep languages of the file name endings that ast-grep parses."""
    return sorted({_LANGUAGES[suffix]: None for suffix in suffixes if suffix in _LANGUAGES})

def unparsed_suffixes(suffixes):
    """Returns the file name endings that ast-grep does not parse."""
    return [suffix for suffix in suffixes if suffix not in _LANGUAGES]

def suppression_rule(tool):
    """Returns the id of the ast_grep rule that finds the suppression markers of a tool."""
    return tool.id + "_suppression"

def suppression_message(tool):
    """Returns the message of a finding on a suppression marker that no reason allows."""
    texts = {text.strip(): None for form in tool.suppressions.ignores for text in form.texts}
    return "Do not suppress %s with %s. Fix the cause instead." % (tool.id, " or ".join(texts))

_REGEX_SPECIAL = "\\.+*?()|[]{}^$"

def _text_pattern(text):
    escaped = "".join(["\\" + c if c in _REGEX_SPECIAL else c for c in text.elems()]).replace(" ", " +")
    if text.startswith("@"):
        return "^@([A-Za-z_.]+[.])?" + escaped[1:]
    if text.startswith("#"):
        return "^# *" + escaped[1:]
    if text.startswith("-"):
        return "^" + escaped
    return escaped

def ignore_pattern(form):
    """Returns the regex that finds a form of an ignore."""
    return form.pattern or "|".join([_text_pattern(text) for text in form.texts])

def reason_message(tool, form):
    """Returns the message of an ignore of that form without a reason, or without a rule where the form takes one."""
    problem = "needs a rule and a reason" if "{rules}" in form.template else "gives no reason"
    return "This %s ignore %s. Write: %s" % (tool.id, problem, form.template.replace("\n", ", then on the next line: ").replace("{rules}", "<rule>").replace("{reason}", "<reason>"))

GUARDED_TOOLS = [tool for tool in TOOLS if tool.suppressions.ignores]

def unguarded_classes(tools = GUARDED_TOOLS, checked = [tool for tool in TOOLS if tool.id == "ast_grep"][0].adapters["lint"]):
    """Returns the sorted classes that a tool with guarded markers checks and ast_grep does not."""
    return sorted({
        class_id: None
        for tool in tools
        for classes in tool.adapters.values()
        for class_id in classes
        if class_id not in checked
    })
