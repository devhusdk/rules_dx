"""The lock tool of every language: the dx subcommand <lang>_lock and the resolver package its lang.json names."""

load("@dx_langs//:langs.bzl", "LANGS")

visibility(["//cli/...", "//tools/visibility"])

LOCK_TOOLS = {
    name + "_lock": hub["resolver"]
    for name, lang in LANGS.items()
    for hub in lang.get("setup", {}).get("hubs", [])
    if hub["resolver"]
}
