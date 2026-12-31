"""Quality tool rows for the dotnet family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "csc",
        suppressions = markers([
            ignore(
                ["#pragma warning disable"],
                [".cs"],
                pattern = "^#\\s*pragma\\s+warning\\s+disable",
                reason = "\\s+\\w[^/\\n]*//",
                template = "#pragma warning disable {rules} // {reason}",
            ),
        ]),
        adapters = {"typecheck": ["csharp"]},
        severity = severity(default = "error"),
        support = [
            row(
                capability = "typecheck",
                classes = ["csharp"],
                context = "target_coupled",
                family = "csharp",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "csharpier",
        suppressions = unguarded(["csharpier-ignore"], LAYOUT_ONLY),
        adapters = {"format": ["csharp"]},
        config = config(
            suffixes = [".csharpierrc", ".json", ".yaml", ".yml"],
            files = [".csharpierrc", ".csharpierrc.json", ".csharpierrc.yaml", ".csharpierrc.yml"],
            ext = "json",
            ships_config = True,
            nearest = True,
            binds_base = False,
        ),
        support = [
            row(
                capability = "format",
                classes = ["csharp"],
                family = "csharp",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "fantomas",
        suppressions = unguarded(["fantomas-ignore"], LAYOUT_ONLY),
        adapters = {"format": ["fsharp"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["fsharp"],
                family = "fsharp",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "fsc",
        suppressions = markers([
            ignore(
                ["#nowarn"],
                [".fs", ".fsx"],
                reason = "[^/\\n]*//",
                template = "#nowarn \"{rules}\" // {reason}",
            ),
        ]),
        adapters = {"typecheck": ["fsharp"]},
        severity = severity(default = "error"),
        support = [
            row(
                capability = "typecheck",
                classes = ["fsharp"],
                context = "target_coupled",
                family = "fsharp",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "fsharplint",
        suppressions = markers([ignore(["fsharplint:disable"], [".fs", ".fsx"], reason = "(?:-next-line|-line)?(?:[ \\t]+[A-Z]\\w+)+\\s*$", template = "// {reason}\n// fsharplint:disable-next-line {rules}", beside = "above")]),
        adapters = {"lint": ["fsharp"]},
        config = config(
            suffixes = [".json"],
            files = ["fsharplint.json"],
            ext = "json",
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["fsharp"],
                context = "target_coupled",
                family = "fsharp",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "roslyn",
        suppressions = markers([
            ignore(
                ["SuppressMessage"],
                [".cs"],
                reason = "(?s:.*?)\\bJustification\\s*=\\s*(?P<reason>[@$]*(\"{3,}[^\"]*\"|\"[^\"]*\")|[\\w.]*[\\w.&&[^nul]][\\w.]*)",
                template = "[SuppressMessage(\"\", \"{rules}\", Justification = \"{reason}\")]",
            ),
        ]),
        adapters = {"lint": ["csharp"]},
        config = config(suffixes = [".globalconfig"], ships_config = True, unread = [".globalconfig"]),
        severity = severity(default = "warning", categories = {
            "CA2100": "error",
            "CA2109": "error",
            "CA2119": "error",
            "CA2153": "error",
            "CA23": "error",
            "CA3": "error",
            "CA5": "error",
        }),
        support = [
            row(
                capability = "lint",
                classes = ["csharp"],
                context = "target_coupled",
                family = "csharp",
                fix = "check_only",
            ),
        ],
    ),
]
