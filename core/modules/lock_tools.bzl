"""The lock and import tools of every language: the dx subcommands <lang>_lock and <lang>_import and the packages its lang.json names."""

load("@dx_langs//:langs.bzl", "LANGS")

visibility(["//cli/...", "//tools/visibility"])

LOCK_TOOLS = {
    name + "_lock": hub["resolver"]
    for name, lang in LANGS.items()
    for hub in lang.get("setup", {}).get("hubs", [])
    if hub["resolver"]
} | {
    name + "_import": hub["import"]["tool"]
    for name, lang in LANGS.items()
    for hub in lang.get("setup", {}).get("hubs", [])
    if "import" in hub
} | {
    name + "_import": lang["setup"]["import"]["tool"]
    for name, lang in LANGS.items()
    if "import" in lang.get("setup", {})
}
