"""The protoc package of the dx_toolchains hub: protobuf's prebuilt protoc for every exec platform, ungated as protobuf registered it."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//core/private:toolchain_target.bzl", "toolchain_target")

visibility(["//core/private"])

# Why: lists platforms as data and restricts no target.
_UPSTREAM_ONLY = [
    ("linux_ppc64le", ["@platforms//os:linux", "@platforms//cpu:ppc64le"], "linux_ppcle_64"),
    ("linux_s390x", ["@platforms//os:linux", "@platforms//cpu:s390x"], "linux_s390_64"),
    ("linux_x86_32", ["@platforms//os:linux", "@platforms//cpu:x86_32"], "linux_x86_32"),
    ("windows_x86_32", ["@platforms//os:windows", "@platforms//cpu:x86_32"], "win32"),
]

def protoc_toolchains():
    """Returns the protoc package of the dx_toolchains hub."""
    lines = ['package(default_visibility = ["//visibility:public"])']
    rows = [(name, PLATFORMS[name]["constraints"], PLATFORMS[name]["names"]["protoc"]) for name in HOST_PLATFORMS] + _UPSTREAM_ONLY
    for name, constraints, repo in rows:
        lines.append("\n" + toolchain_target(
            name = name,
            toolchain = str(Label("@prebuilt_protoc.{}//:prebuilt_protoc_toolchain".format(repo))),
            toolchain_type = str(Label("//core/proto:proto_toolchain_type")),
            exec_compatible_with = constraints,
        ).rstrip("\n"))
    return "\n".join(lines) + "\n"
