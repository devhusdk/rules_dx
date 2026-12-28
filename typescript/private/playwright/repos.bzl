"""Repository names and hub BUILD file of the Chromium headless shell for typescript_playwright_test."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:platform_table.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "emulated_cells")

visibility(["//..."])

def repository_name(platform):
    """Returns the repository name one platform's Chromium is fetched into."""
    return "dx_playwright_chromium_" + platform

def hub_build(platforms):
    """Returns the hub BUILD file selecting one Chromium per platform."""
    serving = {platform: platform for platform in platforms} | emulated_cells(platforms)
    platforms = sorted(serving)
    no_match = ("typescript_playwright_test has no pinned Chromium for this platform; " +
                "supported: " + ", ".join(platforms))
    lines = [render_config_settings({platform: platform_constraints(platform) for platform in platforms}, visibility = ["//visibility:public"])]
    for target, source in (("browsers", "browsers"), ("closure", "closure"), ("marker", "marker")):
        actual = render_select([(":" + platform, "@%s//:%s" % (repository_name(serving[platform]), source)) for platform in platforms], no_match_error = no_match)
        lines += ["", "alias(", '    name = "%s",' % target, "    actual = %s," % actual, '    visibility = ["//visibility:public"],', ")"]
    return "\n".join(lines) + "\n"
