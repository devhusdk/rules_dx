"""Reads the recorded reasons that languages and tools do not run on a platform."""

load("//core/modules:langs.bzl", "LANGS")
load("//core/modules:platforms.bzl", "PLATFORMS")
load("//core/quality:support.bzl", "SUPPORT_RECORDS")
load("//core/quality:unavailable_tool.bzl", "DxRecordedReasonsInfo")
load("//core/quality/artifacts:hub.bzl", "UNSUPPORTED_TOOLS")

visibility(["//core/quality"])

def recorded_reasons(platform):
    """Returns the DxRecordedReasonsInfo fields of a platform."""
    return {
        "langs": {
            lang: manifest["unsupported"][platform]
            for lang, manifest in LANGS.items()
            if platform in manifest.get("unsupported", {})
        },
        "platform": platform,
        "platform_reason": PLATFORMS.get(platform, {}).get("unsupported", ""),
        "tools": UNSUPPORTED_TOOLS.get(platform, {}) | {
            record["tool"]: record["unsupported"][platform]
            for record in SUPPORT_RECORDS
            if platform in record.get("unsupported", {})
        },
    }

def _recorded_reasons_impl(ctx):
    return [DxRecordedReasonsInfo(**recorded_reasons(ctx.attr.platform))]

dx_recorded_reasons = rule(
    implementation = _recorded_reasons_impl,
    attrs = {"platform": attr.string(doc = "The platform name, or empty on a platform that is no host.")},
    doc = "Gives the recorded reasons that languages and tools do not run on one platform.",
)
