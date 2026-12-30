"""The Swift runtime that a library carries into a binary that no Swift rule links."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_swift//swift:swift_common.bzl", "swift_common")

visibility("//swift/private")

def _impl(ctx):
    runtime = swift_common.get_toolchain(ctx).static_runtime_cc_info
    infos = [runtime] if runtime else []
    return [cc_common.merge_cc_infos(cc_infos = infos + [dep[CcInfo] for dep in ctx.attr.deps])]

swift_static_runtime = rule(
    implementation = _impl,
    attrs = {"deps": attr.label_list(providers = [CcInfo])},
    doc = "Provides the static Swift runtime that swift_binary and swift_test link.",
    provides = [CcInfo],
    toolchains = swift_common.use_toolchain(),
)
