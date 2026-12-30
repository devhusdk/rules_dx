"""The tool, class and platform claims that no test case proves yet."""

visibility(["//core/quality"])

_EVERY_PLATFORM = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]

_NOT_LINUX_X86_64 = ["linux_arm64", "macos_arm64", "windows_arm64", "windows_x86_64"]

_WINDOWS = ["windows_arm64", "windows_x86_64"]

# Why: #20555 tracks the missing cases; these claims are older than the gate that asks for a case per class and platform.
UNPROVEN_CLAIMS = {
    "container_structure_test:typecheck": [
        (["oci_image"], _NOT_LINUX_X86_64),
    ],
    "fsharplint:lint": [
        (["fsharp"], _NOT_LINUX_X86_64),
    ],
    "javac:typecheck": [
        (["java"], _WINDOWS),
    ],
    "kotlinc:typecheck": [
        (["kotlin"], _WINDOWS),
    ],
    "roslyn:lint": [
        (["csharp"], _NOT_LINUX_X86_64),
    ],
    "scalac:typecheck": [
        (["scala"], _WINDOWS),
    ],
    "schema_check:typecheck": [
        (["ansible", "api_spec", "api_spec_ref", "cloudformation", "github_workflow", "helm", "kubernetes"], _EVERY_PLATFORM),
    ],
    "sorbet:typecheck": [
        (["ruby"], ["linux_arm64", "macos_arm64"]),
    ],
    "trivy_image_config:lint": [
        (["oci_image"], _NOT_LINUX_X86_64),
    ],
    "weeder:lint": [
        (["haskell"], ["linux_arm64", "macos_arm64"]),
    ],
}
