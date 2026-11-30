"""Explicit platform-keyed tool repository selection."""

load("//core:hub.bzl", "render_config_settings", "render_select", "render_unsupported_target", "unsupported_branches")

visibility(["//core/...", "//deploy/..."])

PLATFORM_CONSTRAINTS = {
    "linux_x86_64": ["os_linux", "cpu_x86_64"],
    "linux_arm64": ["os_linux", "cpu_arm64"],
    "macos_arm64": ["os_macos", "cpu_arm64"],
    "windows_x86_64": ["os_windows", "cpu_x86_64"],
    "macos_x86_64": ["os_macos", "cpu_x86_64"],
    "windows_arm64": ["os_windows", "cpu_arm64"],
}

TOOL_PLATFORMS = [
    "linux_x86_64",
    "linux_arm64",
    "macos_arm64",
    "windows_x86_64",
]

PLATFORM_FALLBACKS = {
    "windows_arm64": "windows_x86_64",
}

EMULATED_TOOLS = {
    "windows_arm64": [
        "cargo_deny",
        "chktex",
        "container_structure_test",
        "hadolint",
        "hlint",
        "keep_sorted",
        "latexindent",
        "lychee",
        "mdbook",
        "opa",
        "ormolu",
        "pkl",
        "regal",
        "scalafmt",
        "shellcheck",
        "shfmt",
        "stylua",
        "tflint",
        "trivy",
    ],
}

PARTIAL_TOOL_PLATFORMS = {
    "hlint": ["linux_x86_64", "windows_x86_64"],
    "nixfmt": ["linux_x86_64"],
    "ormolu": ["linux_x86_64", "macos_arm64", "windows_x86_64"],
}

UNAVAILABLE_TARGET = "dx_unavailable"

UNSUPPORTED_TOOLS = {
    "macos_x86_64": {
        "cargo_deny": "upstream releases only aarch64-apple-darwin for macOS",
        "latexindent": "upstream releases one arm64 latexindent-macos binary",
        "pkl": "upstream releases only pkl-macos-aarch64 for macOS",
    },
}

ARTIFACT_PLATFORMS = list(PLATFORM_CONSTRAINTS.keys())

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

def hub_build(artifacts, constraints):
    """Renders the hub BUILD file for one tool-to-platform repository map."""
    lines = [_config_settings(constraints)]
    if [tool for tool in artifacts if tool in PARTIAL_TOOL_PLATFORMS]:
        lines.append('filegroup(\n    name = "%s",\n    srcs = [],\n)\n' % UNAVAILABLE_TARGET)
    if [tool for tool in artifacts if unsupported_platforms(tool)]:
        lines.append(render_unsupported_target() + "\n")
    for tool in sorted(artifacts.keys()):
        lines.append(_alias(resolved_entries(artifacts[tool]), tool))
    return "\n".join(lines)

def unsupported_platforms(tool):
    """Returns the selectable platforms one tool is marked unsupported on."""
    return [platform for platform in ARTIFACT_PLATFORMS if tool in UNSUPPORTED_TOOLS.get(platform, {})]

def _platform_names():
    """Returns the selectable platform names as one list."""
    return ", ".join(ARTIFACT_PLATFORMS)

def _config_settings(constraints):
    return render_config_settings({platform: [constraints[attr] for attr in PLATFORM_CONSTRAINTS[platform]] for platform in ARTIFACT_PLATFORMS}) + "\n"

def _alias(entries, tool):
    branches = branch_labels(entries).items() + unsupported_branches(unsupported_platforms(tool))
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
