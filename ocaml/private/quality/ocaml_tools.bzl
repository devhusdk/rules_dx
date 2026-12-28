"""Quality tool rows for the ocaml family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ocaml",
        suppressions = markers([
            ignore(["[@@@ocaml.warning", "[@@@warning", "[@@ocaml.warning", "[@@warning", "[@ocaml.warning", "[@warning"], [".ml", ".mli"], reason = "\\s*\"[^\"]+\"", template = "(* {reason} *)\n[@@@ocaml.warning \"-{rules}\"]", beside = "around"),
            ignore(["[@@@ocaml.warning", "[@@@warning", "[@@ocaml.warning", "[@@warning", "[@ocaml.warning", "[@warning"], [".ml", ".mli"], pattern = "\\[@+(?:ocaml\\.)?warning\\s+\"[^\"]*-[aA]"),
        ]),
        adapters = {"typecheck": ["ocaml"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["ocaml"],
                context = "target_coupled",
                family = "ocaml",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "topiary",
        suppressions = NO_MARKERS,
        adapters = {"format": ["ocaml"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["ocaml"],
                family = "ocaml",
                fix = "supported",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "zanuda",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["ocaml"]},
        config = config(suffixes = [".txt"], ships_config = True, binds_base = False),
        support = [
            row(
                capability = "lint",
                classes = ["ocaml"],
                context = "target_coupled",
                family = "ocaml",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64"],
                transport = "single",
                unsupported = {
                    "windows_arm64": "no zanuda prebuilt is published for Windows",
                    "windows_x86_64": "no zanuda prebuilt is published for Windows",
                },
            ),
        ],
    ),
]
