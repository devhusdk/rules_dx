"""Quality tool rows for the text family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "row", "severity", "tool", "unguarded")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "docstrfmt",
        suppressions = NO_MARKERS,
        adapters = {"format": ["rst"]},
        config = config(
            suffixes = [".toml"],
            files = ["docstrfmt.toml"],
            ext = "toml",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["rst"],
                family = "rst",
                fix = "supported",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "keep_sorted",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["text"]},
        concerns = {"lint": "sorting"},
        support = [
            row(
                capability = "lint",
                classes = ["text"],
                family = "text",
                fix = "supported",
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "vale",
        suppressions = unguarded(["vale off"], "Prose quotes the marker, and a guard that reads text cannot tell a quote from a comment."),
        adapters = {"lint": ["asciidoc", "markdown", "rst"]},
        concerns = {"lint": "prose"},
        config = config(
            suffixes = [".ini"],
            files = [".vale", "_vale", "vale.ini", ".vale.ini", "_vale.ini", ".config/vale.ini"],
            ext = "ini",
            comment = "#",
            extend_base = "StylesPath = {folder}/styles\n",
            base_file = "styles/.vale-config/base.ini",
            base_files = ["styles/Dx/Filler.yml", "styles/Dx/Markers.yml", "styles/Dx/Placeholders.yml"],
            root_name = ".vale.ini",
            root_only = True,
            references = ["ini:StylesPath"],
            ships_config = True,
        ),
        severity = severity(categories = {"Dx.": "error"}),
        support = [
            row(
                capability = "lint",
                classes = ["asciidoc"],
                family = "asciidoc",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["markdown"],
                family = "markdown",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["rst"],
                family = "rst",
                fix = "check_only",
            ),
        ],
    ),
]
