"""Validators for the image deploy rule."""

load("//core:platform.bzl", "PLATFORM_LABELS")
load("//core/modules:versions.bzl", "DOTNET_VERSION")

visibility("private")

IMAGE_BASES = {
    "cc": {
        "linux/amd64": "@distroless_cc_linux_amd64",
        "linux/arm64": "@distroless_cc_linux_arm64_v8",
    },
    "dotnet": {
        "linux/amd64": "@dotnet_runtime_linux_amd64",
        "linux/arm64": "@dotnet_runtime_linux_arm64",
    },
    "java": {
        "linux/amd64": "@distroless_java_linux_amd64",
        "linux/arm64": "@distroless_java_linux_arm64_v8",
    },
    "node": {
        "linux/amd64": "@distroless_nodejs_linux_amd64",
        "linux/arm64": "@distroless_nodejs_linux_arm64_v8",
    },
    "python": {
        "linux/amd64": "@distroless_python_linux_amd64",
        "linux/arm64": "@distroless_python_linux_arm64_v8",
    },
    "static": {
        "linux/amd64": "@distroless_static_linux_amd64",
        "linux/arm64": "@distroless_static_linux_arm64_v8",
    },
}

IMAGE_APP_BASES = ["dotnet", "node", "python"]

IMAGE_DEFAULT_BASES = ["static", "cc"]

IMAGE_RUNTIMES = {
    "dotnet": {
        "linux/amd64": "@dotnet_sdk." + DOTNET_VERSION + "_x86_64-unknown-linux-gnu//:runtime",
        "linux/arm64": "@dotnet_sdk." + DOTNET_VERSION + "_arm64-unknown-linux-gnu//:runtime",
    },
    "java": {
        "linux/amd64": "@remotejdk25_linux//:jdk",
        "linux/arm64": "@remotejdk25_linux_aarch64//:jdk",
    },
    "node": {
        "linux/amd64": "@nodejs_linux_amd64//:node_bin",
        "linux/arm64": "@nodejs_linux_arm64//:node_bin",
    },
    "python": {
        "linux/amd64": "@python_x86_64_unknown_linux_gnu//:files",
        "linux/arm64": "@python_aarch64_unknown_linux_gnu//:files",
    },
}

_IMAGE_PLATFORMS = {
    "linux_arm64": "linux/arm64",
    "linux_arm64_musl": "linux/arm64",
    "linux_x86_64": "linux/amd64",
    "linux_x86_64_musl": "linux/amd64",
}

IMAGE_LABEL_PLATFORMS = {str(PLATFORM_LABELS[name]): platform for name, platform in _IMAGE_PLATFORMS.items()}

def image_options_error(binary, base, platforms, main = None, main_class = None, runtime = False, extra_binaries = []):
    """Validates the oci_image_from_binary arguments."""
    if type(binary) != "string" or binary == "":
        return "oci_image_from_binary: invalid binary '" + str(binary) + "': want a binary target label"
    if type(extra_binaries) != "list" or [extra for extra in extra_binaries if type(extra) != "string" or extra == ""]:
        return "oci_image_from_binary: invalid extra_binaries '" + str(extra_binaries) + "': want a list of binary target labels"
    names = {}
    for label in [binary] + extra_binaries:
        name = label.rsplit(":", 1)[1] if ":" in label else label.rsplit("/", 1)[-1]
        if name in names:
            return ("oci_image_from_binary: %s and %s would both be /app/%s" % (names[name], label, name))
        names[name] = label
    if base != None and base not in IMAGE_BASES:
        return ("oci_image_from_binary: invalid base '" + str(base) +
                "': want one of " + ", ".join(sorted(IMAGE_BASES)))
    if type(platforms) != "list" or len(platforms) == 0:
        return "oci_image_from_binary: want at least one platform, one of " + ", ".join(_IMAGE_PLATFORMS)
    for platform in platforms:
        if platform not in IMAGE_LABEL_PLATFORMS:
            return ("oci_image_from_binary: invalid platform '" + str(platform) +
                    "': want one of " + ", ".join(_IMAGE_PLATFORMS))
    if len({IMAGE_LABEL_PLATFORMS[platform]: True for platform in platforms}) != len(platforms):
        return "oci_image_from_binary: want one platform per architecture, got " + ", ".join(platforms)
    if runtime and base not in IMAGE_RUNTIMES:
        return "oci_image_from_binary: runtime only applies to the python, java, node and dotnet bases"
    if base not in ("python", "java", "node", "dotnet") and (main or main_class):
        return "oci_image_from_binary: main and main_class only apply to the python, java, node and dotnet bases"
    return ""
