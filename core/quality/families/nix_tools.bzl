"""Quality tool rows for the nix family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "QUALITY_CRATES_UNSUPPORTED", "config", "ignore", "markers", "row", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "deadnix",
        suppressions = markers([
            ignore(
                ["deadnix: skip"],
                [".nix"],
                pattern = "deadnix: skip",
                reason = "\\s",
                template = "# deadnix: skip {reason}",
            ),
        ]),
        adapters = {"lint": ["nix"]},
        config = config(suffixes = [".txt"], ships_config = True, binds_base = False),
        support = [
            row(
                capability = "lint",
                classes = ["nix"],
                family = "nix",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"],
                unsupported = QUALITY_CRATES_UNSUPPORTED,
            ),
        ],
    ),
    tool(
        id = "nixfmt",
        suppressions = NO_MARKERS,
        adapters = {"format": ["nix"]},
        support = [
            row(
                capability = "format",
                classes = ["nix"],
                family = "nix",
                fix = "supported",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64"],
                unsupported = {
                    "windows_arm64": "nixfmt depends on the unix package and does not build on Windows",
                    "windows_x86_64": "nixfmt depends on the unix package and does not build on Windows",
                },
            ),
        ],
    ),
]
