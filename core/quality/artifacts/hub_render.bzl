"""Renders the hub BUILD file for the standalone tool repositories; kept apart from the platform constants so aspects that load those constants do not load run-time repo labels."""

load("//core:cells.bzl", "unsupported")
load("//core:hub.bzl", "UNSUPPORTED_TARGET", "render_config_settings", "render_select", "render_unsupported_target")
load("//core/quality/artifacts:hub.bzl", "ARTIFACT_PLATFORMS", "PARTIAL_TOOL_PLATFORMS", "PLATFORM_CONSTRAINTS", "PLATFORM_FALLBACKS", "UNAVAILABLE_TARGET", "UNSUPPORTED_TOOLS")

visibility(["//core/...", "//deploy/..."])

_ARTIFACT_KEYS = [
    "archive",
    "cpu",
    "executable",
    "executable_sha256",
    "os",
    "sha256",
    "tool",
    "url",
]

def ordered_platforms(entries):
    """Returns the platform keys one tool map holds, in platform order."""
    return [platform for platform in ARTIFACT_PLATFORMS if platform in entries]

def resolved_entries(entries):
    """Returns one tool map plus fallback platforms it has no native artifact for."""
    resolved = dict(entries)
    for platform, source in PLATFORM_FALLBACKS.items():
        if platform not in resolved and source in entries:
            resolved[platform] = entries[source]
    return resolved

def artifact_metadata_errors(artifacts):
    """Returns one error string per artifact with missing or duplicated metadata."""
    errors = []
    declared = {}
    for artifact in artifacts:
        if type(artifact) != "dict":
            errors.append("artifact is a " + type(artifact) + ", want an object of artifact metadata")
            continue
        tool = str(artifact.get("tool", ""))
        missing = [key for key in _ARTIFACT_KEYS if artifact.get(key, "") == ""]
        if "archive" not in missing and (
            type(artifact["archive"]) != "dict" or
            artifact["archive"].get("format", "") == ""
        ):
            missing.append("archive.format")
        if len(missing) > 0:
            errors.append("artifact '" + tool + "' is missing " + ", ".join(missing))
        if artifact.get("os", "") == "" or artifact.get("cpu", "") == "":
            continue
        platform = str(artifact["os"]) + "_" + str(artifact["cpu"])
        if platform not in PLATFORM_CONSTRAINTS:
            errors.append("artifact '" + tool + "' names unsupported platform '" + platform +
                          "'; want one of " + _platform_names())
        entry = tool + "/" + platform
        if entry in declared:
            errors.append("artifact '" + entry + "' is declared twice: '" + declared[entry] +
                          "' and '" + str(artifact.get("url", "")) + "'")
        else:
            declared[entry] = str(artifact.get("url", ""))
    return errors

def artifact_map_errors(artifacts):
    """Returns one error string per invalid tool-to-platform repository map."""
    errors = []
    selected = {}
    for tool in sorted(artifacts.keys()):
        entries = artifacts[tool]
        if tool == "":
            errors.append("one tool name is empty")
        if type(entries) != "dict":
            errors.append("tool '" + tool + "' maps platforms to a " + type(entries) +
                          ", want an object keyed by platform")
            continue
        if len(entries) == 0:
            errors.append("tool '" + tool + "' has no artifact for any platform")
        for platform in sorted(entries.keys()):
            repo = entries[platform]
            if platform not in PLATFORM_CONSTRAINTS:
                errors.append("tool '" + tool + "' names unsupported platform '" + platform +
                              "'; want one of " + _platform_names())
            if type(repo) != "string" or repo == "":
                errors.append("tool '" + tool + "' platform '" + platform + "' has no repository name")
                continue
            selection = tool + "/" + platform
            if repo in selected:
                errors.append("repository '" + repo + "' is selected by both '" + selected[repo] +
                              "' and '" + selection + "'")
            else:
                selected[repo] = selection
    return errors

def branch_labels(entries):
    """Returns the platform-keyed tool repository labels for one tool map."""
    return {":" + platform: "@" + entries[platform] + "//:tool" for platform in ordered_platforms(entries)}

def no_match_error(entries, tool):
    """Returns the diagnostic for a tool without an artifact for the execution platform."""
    return ("rules_dx: no " + tool + " artifact for this execution platform; want one of " +
            ", ".join(ordered_platforms(entries)) + ".")

def platform_repeat_message(first, second):
    """Returns the error for a second dx_tools.platform tag, naming both modules."""
    return "dx_tools.platform may be declared at most once; declared by %s, then again by %s" % (first, second)

def hub_build(artifacts, constraints):
    """Renders the hub BUILD file for one tool-to-platform repository map."""
    lines = [_config_settings(constraints)]
    if [tool for tool in artifacts if tool in PARTIAL_TOOL_PLATFORMS]:
        lines.append('filegroup(\n    name = "%s",\n    srcs = [],\n)\n' % UNAVAILABLE_TARGET)
    for tool in sorted(artifacts.keys()):
        if unsupported_platforms(tool):
            lines.append(render_unsupported_target(unsupported("tool_" + tool), _unsupported_target(tool)) + "\n")
        lines.append(_alias(resolved_entries(artifacts[tool]), tool))
    return "\n".join(lines)

def unsupported_platforms(tool):
    """Returns the selectable platforms one tool is marked unsupported on."""
    return [platform for platform in ARTIFACT_PLATFORMS if tool in UNSUPPORTED_TOOLS.get(platform, {})]

def _unsupported_target(tool):
    return UNSUPPORTED_TARGET + "_" + tool

def _platform_names():
    """Returns the selectable platform names as one list."""
    return ", ".join(ARTIFACT_PLATFORMS)

def _config_settings(constraints):
    return render_config_settings({platform: [constraints[attr] for attr in PLATFORM_CONSTRAINTS[platform]] for platform in ARTIFACT_PLATFORMS}) + "\n"

def _alias(entries, tool):
    branches = branch_labels(entries).items() + [(":" + platform, ":" + _unsupported_target(tool)) for platform in unsupported_platforms(tool)]
    if tool in PARTIAL_TOOL_PLATFORMS:
        actual = render_select(branches, default = ":" + UNAVAILABLE_TARGET)
    else:
        actual = render_select(branches, no_match_error = no_match_error(entries, tool))
    return "\n".join([
        "alias(",
        '    name = "%s",' % tool,
        "    actual = %s," % actual,
        '    visibility = ["//visibility:public"],',
        ")",
    ]) + "\n"
