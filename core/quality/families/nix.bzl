"""Nix real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "deadnix": {
        "kind": "executable",
        "resources": "light",
    },
    "nixfmt": {
        "fallback": "a nixfmt executable",
        "kind": "file",
        "resources": "light",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "nix",
)

MEMBER = real_member(_CFG)

real_nix_format_aspect = real_make_aspect(_CFG, "real_nix_format")

real_nix_lint_aspect = real_make_aspect(_CFG, "real_nix_lint")
