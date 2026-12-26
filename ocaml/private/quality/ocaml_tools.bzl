"""Quality tool rows for the ocaml family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ocaml",
        adapters = {"typecheck": ["ocaml"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["ocaml"],
                context = "target_coupled",
                family = "ocaml",
                fix = "check_only",
                platforms = LANGS["ocaml"]["platforms"],
                unsupported = LANGS["ocaml"]["unsupported"],
            ),
        ],
    ),
    tool(
        id = "topiary",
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
                    "windows_arm64": "zanuda needs the .cmt files of an OCaml build, and OCaml has no Windows cell",
                    "windows_x86_64": "zanuda needs the .cmt files of an OCaml build, and OCaml has no Windows cell",
                },
            ),
        ],
    ),
]
