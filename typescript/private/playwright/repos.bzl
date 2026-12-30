"""Repository names and hub BUILD files of the Playwright browsers."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:platform_table.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "emulated_cells")

visibility(["//..."])

def repository_name(engine, platform):
    """Returns the repository name one platform's browser is fetched into."""
    return "dx_playwright_%s_%s" % (engine, platform)

def hub_build(engine, platforms):
    """Returns the hub BUILD file selecting one build of a browser per platform."""
    serving = {platform: platform for platform in platforms} | emulated_cells(platforms)
    platforms = sorted(serving)
    no_match = ("rules_dx pins no Playwright %s for this platform (macOS has Chromium only); " % engine +
                "supported: " + ", ".join(platforms))
    lines = [render_config_settings({platform: platform_constraints(platform) for platform in platforms}, visibility = ["//visibility:public"])]
    for target in ("browsers", "closure", "marker"):
        actual = render_select([(":" + platform, "@%s//:%s" % (repository_name(engine, serving[platform]), target)) for platform in platforms], no_match_error = no_match)
        lines += ["", "alias(", '    name = "%s",' % target, "    actual = %s," % actual, '    visibility = ["//visibility:public"],', ")"]
    return "\n".join(lines) + "\n"
