"""Explicit platform-keyed tool repository selection."""

load("//core/modules:platforms.bzl", "EMULATED_BY", "HOST_PLATFORMS", "PLATFORMS", "SUPPORTED_PLATFORMS")

visibility(["//core/...", "//deploy/..."])

def _x86_64_first(platform):
    """Returns the sort key that groups platforms by OS, with x86_64 first."""
    return (PLATFORMS[platform]["os"], 0 if PLATFORMS[platform]["cpu"] == "x86_64" else 1)

TOOL_PLATFORMS = sorted(
    [platform for platform in SUPPORTED_PLATFORMS if platform not in EMULATED_BY],
    key = _x86_64_first,
)

ARTIFACT_PLATFORMS = TOOL_PLATFORMS + [platform for platform in HOST_PLATFORMS if platform not in TOOL_PLATFORMS]

PLATFORM_CONSTRAINTS = {
    platform: ["os_" + PLATFORMS[platform]["os"], "cpu_" + PLATFORMS[platform]["cpu"]]
    for platform in ARTIFACT_PLATFORMS
}

PLATFORM_FALLBACKS = EMULATED_BY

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
