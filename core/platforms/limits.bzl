"""The rules and parts of a language that run on fewer platforms than the language, from the limits of each lang.json."""

load("//core:cells.bzl", "compat_cases")
load("//core/modules:langs.bzl", "LANGS")
load("//core/modules:platforms.bzl", "PLATFORMS", "SUPPORTED_PLATFORMS")

visibility("//...")

def _limit(row):
    platforms = row.get("platforms", [])
    return {
        "platforms": platforms,
        "reason": row["reason"],
        "title": row["title"],
        "unsupported": {platform: row["reason"] for platform in SUPPORTED_PLATFORMS if platform not in platforms},
    }

LIMITS = {
    name: _limit(row)
    for manifest in LANGS.values()
    for name, row in manifest.get("limits", {}).items()
}

def limit_by_os(name):
    """Returns a target_compatible_with select that accepts the operating systems of a limit's platforms, on every CPU."""
    systems = {PLATFORMS[platform]["os"]: None for platform in LIMITS[name]["platforms"]}
    return select(compat_cases([Label("@platforms//os:" + system) for system in sorted(systems)], name))
