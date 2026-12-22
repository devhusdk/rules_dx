"""The rules and parts of a language that run on fewer platforms than the language, from the limits of each lang.json."""

load("//core/modules:langs.bzl", "LANGS")
load("//core/modules:platforms.bzl", "SUPPORTED_PLATFORMS")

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
