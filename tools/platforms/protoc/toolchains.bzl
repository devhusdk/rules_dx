"""The protoc package of the dx_toolchains hub: protobuf's prebuilt protoc for every exec platform, gated by toolchains_on."""

load("//core:toolchain.bzl", "toolchain_target")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

_PREBUILT = {
    "linux_arm64": "linux_aarch_64",
    "linux_x86_64": "linux_x86_64",
    "macos_arm64": "osx_aarch_64",
    "macos_x86_64": "osx_x86_64",
    "windows_arm64": "win64",
    "windows_x86_64": "win64",
}

_UPSTREAM_ONLY = [
    ("linux_ppc64le", ["@platforms//os:linux", "@platforms//cpu:ppc64le"], "linux_ppcle_64"),
    ("linux_s390x", ["@platforms//os:linux", "@platforms//cpu:s390x"], "linux_s390_64"),
    ("linux_x86_32", ["@platforms//os:linux", "@platforms//cpu:x86_32"], "linux_x86_32"),
    ("windows_x86_32", ["@platforms//os:windows", "@platforms//cpu:x86_32"], "win32"),
]

def protoc_toolchains():
    """Returns the protoc package of the dx_toolchains hub."""
    lines = ['package(default_visibility = ["//visibility:public"])']
    rows = [(name, PLATFORMS[name]["constraints"], _PREBUILT[name]) for name in HOST_PLATFORMS] + _UPSTREAM_ONLY
    for name, constraints, repo in rows:
        lines.append("\n" + toolchain_target(
            name = name,
            toolchain = str(Label("@prebuilt_protoc.{}//:prebuilt_protoc_toolchain".format(repo))),
            toolchain_type = str(Label("@protobuf//bazel/private:proto_toolchain_type")),
            exec_compatible_with = constraints,
            target_settings = [str(Label("//config:toolchains_on"))],
        ).rstrip("\n"))
    return "\n".join(lines) + "\n"
