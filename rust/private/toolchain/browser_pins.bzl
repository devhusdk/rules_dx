"""Checks and hub BUILD files of the browser tools pinned in rust/pins.json."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:platform_table.bzl", "platform_constraints")

visibility(["//rust/private", "//rust/tests"])

BROWSER_TOOLS = ["firefox", "geckodriver"]

_CELL_KEYS = ["binary", "sha256", "type", "urls"]

def browser_platforms(pins):
    """Returns the platforms that every browser tool is pinned for."""
    return [platform for platform in sorted(pins[BROWSER_TOOLS[0]]["cells"]) if all([platform in pins[tool]["cells"] for tool in BROWSER_TOOLS])]

def hub_name(tool):
    """Returns the name of the repository that selects a tool for the platform."""
    return "dx_" + tool

def repository_name(tool, platform):
    """Returns the repository name one platform's tool is acquired into."""
    return hub_name(tool) + "_" + platform

def artifact_errors(tool, pins):
    """Returns one error string per cell of a tool that is not ready to download."""
    errors = []
    for platform in sorted(pins["cells"].keys()):
        cell = pins["cells"][platform]
        missing = [key for key in _CELL_KEYS if not cell.get(key)]
        if len(missing) > 0:
            errors.append("{} cell '{}' is missing {}".format(tool, platform, ", ".join(missing)))
            continue
        stem = cell["urls"][0].rsplit("/", 1)[-1]
        if pins["version"] not in stem or not stem.endswith("." + cell["type"]):
            errors.append("{} cell '{}' url is '{}', want a {} .{} file".format(tool, platform, cell["urls"][0], pins["version"], cell["type"]))
    return errors

def tool_build(binary):
    """Returns the BUILD file exposing one acquired tree and its `binary`, which brings the tree as runfiles."""
    return "\n".join([
        "filegroup(",
        '    name = "binary",',
        '    srcs = ["extracted/%s"],' % binary,
        '    data = [":tree"],',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "tree",',
        '    srcs = glob(["extracted/**"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def hub_build(tool, pins):
    """Returns the hub BUILD file selecting one pinned artifact of a tool per platform."""
    platforms = sorted(pins["cells"].keys())
    no_match_error = "rules_dx: no pinned {} {} artifact for this execution platform; want one of {}".format(tool, pins["version"], ", ".join(platforms))
    lines = [render_config_settings({platform: platform_constraints(platform) for platform in platforms})]
    for target, source in ((tool, "binary"), ("tree", "tree")):
        actual = render_select([(":" + platform, "@%s//:%s" % (repository_name(tool, platform), source)) for platform in platforms], no_match_error = no_match_error)
        lines += ["", "alias(", '    name = "%s",' % target, "    actual = %s," % actual, '    visibility = ["//visibility:public"],', ")"]
    return "\n".join(lines) + "\n"
