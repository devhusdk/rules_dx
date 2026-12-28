"""Quality tool rows for the beam family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "credo",
        suppressions = markers([ignore(["credo:disable"], [".ex", ".exs"], reason = "(?:-[\\w-]+(?::-?\\d+)?)?[ \\t]+[A-Z][\\w.]+\\s*$", template = "# {reason}\n# credo:disable-for-next-line {rules}", beside = "above")]),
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
        suppressions = markers([
            ignore(["-dialyzer("], [".erl", ".hrl"], reason = "\\s*[\\w\\[{]", template = "% {reason}\n-dialyzer({rules}).", beside = "around"),
            ignore(["@dialyzer"], [".ex", ".exs"], reason = "[\\s(]+[:\\w\\[{]", template = "# {reason}\n@dialyzer {rules}", beside = "around"),
        ]),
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
        suppressions = markers([ignore(["-elvis("], [".erl", ".hrl"], reason = "\\s*\\[?\\s*\\{", template = "% {reason}\n-elvis([{elvis_style, {rules}, disable}]).", beside = "around")]),
        adapters = {"lint": ["erlang"]},
        config = config(
            suffixes = ["elvis.config", ".config"],
            files = ["elvis.config"],
            ext = "config",
            comment = "%",
            ships_config = True,
        ),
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
        suppressions = markers([
            ignore(["@compile {:no_warn_undefined", "@compile {:nowarn"], [".ex", ".exs"], reason = "(?:_\\w+)?\\s*,\\s*[\\w:{\\[]", template = "# {reason}\n@compile {:no_warn_undefined, {rules}}", beside = "around"),
            ignore(["@compile {:no_warn_undefined"], [".ex", ".exs"], pattern = "@compile \\{:no_warn_undefined\\s*,\\s*:all\\b"),
        ]),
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
        suppressions = markers([ignore(["-compile(nowarn", "-compile([nowarn", "-compile({nowarn"], [".erl", ".hrl"], reason = "_\\w+", template = "% {reason}\n-compile(nowarn_{rules}).", beside = "around")]),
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
