"""Quality tool rows for the beam family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "credo",
        suppressions = markers([ignore(["credo:disable"], [".ex", ".exs"])]),
        adapters = {"lint": ["elixir"]},
        config = config(
            suffixes = [".exs"],
            files = [".credo.exs", "config/.credo.exs"],
            ext = "exs",
            comment = "#",
            refused = {"credo": "dx has only the checks that Credo contains"},
            ships_config = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["elixir"],
                family = "elixir",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "dialyzer",
        suppressions = markers([ignore(["-dialyzer(", "@dialyzer"], [".erl", ".ex", ".exs", ".hrl"])]),
        adapters = {"typecheck": ["erlang", "elixir"]},
        severity = severity(default = "error"),
        support = [
            row(
                capability = "typecheck",
                classes = ["erlang"],
                context = "target_coupled",
                family = "erlang",
                fix = "check_only",
            ),
            row(
                capability = "typecheck",
                classes = ["elixir"],
                context = "target_coupled",
                family = "elixir",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "elvis",
        suppressions = markers([ignore(["-elvis("], [".erl", ".hrl"])]),
        adapters = {"lint": ["erlang"]},
        config = config(suffixes = ["elvis.config", ".config"], ships_config = True, unread = ["elvis.config"]),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["erlang"],
                family = "erlang",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "elixirc",
        suppressions = markers([ignore(["@compile {:nowarn"], [".ex", ".exs"])]),
        adapters = {"typecheck": ["elixir"]},
        concerns = {"typecheck": "unused_code"},
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "typecheck",
                classes = ["elixir"],
                context = "target_coupled",
                family = "elixir",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "erlc",
        suppressions = markers([ignore(["-compile(nowarn", "-compile([nowarn", "-compile({nowarn"], [".erl", ".hrl"])]),
        adapters = {"typecheck": ["erlang"]},
        concerns = {"typecheck": "unused_code"},
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "typecheck",
                classes = ["erlang"],
                context = "target_coupled",
                family = "erlang",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "erlfmt",
        suppressions = unguarded(["erlfmt-ignore"], LAYOUT_ONLY),
        adapters = {"format": ["erlang"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["erlang"],
                family = "erlang",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "mix_format",
        suppressions = NO_MARKERS,
        adapters = {"format": ["elixir"]},
        config = config(
            suffixes = [".exs"],
            files = [".formatter.exs"],
            ext = "exs",
            comment = "#",
            ships_config = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["elixir"],
                family = "elixir",
                fix = "supported",
            ),
        ],
    ),
]
