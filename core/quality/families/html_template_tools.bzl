"""Quality tool rows for the html_template family."""

load("//core/quality:tool_defs.bzl", "config", "ignore", "markers", "row", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "djlint",
        suppressions = markers([
            ignore(
                ["djlint:off"],
                [".gohtml", ".hbs", ".htm", ".html", ".j2", ".jinja", ".jinja2", ".njk", ".tmpl"],
                pattern = "(?i)djlint:\\s*off",
                reason = "([\\s,]+[A-Z][0-9]{3})+(?P<reason>\\s([^A-Z]|([A-Z]+[0-9]{0,2})+([^A-Z0-9]|$))*)$",
                template = "<!-- djlint:off {rules} {reason} -->",
            ),
        ]),
        adapters = {
            "format": ["html_template"],
            "lint": ["html_template"],
        },
        config = config(suffixes = ["djlint.toml", ".djlintrc"], files = ["djlint.toml", ".djlint.toml", ".djlintrc"], ships_config = True, binds_base = False, format_needs_config = True),
        support = [
            row(
                capability = "format",
                classes = ["html_template"],
                family = "html_template",
                fix = "supported",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["html_template"],
                family = "html_template",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
]
