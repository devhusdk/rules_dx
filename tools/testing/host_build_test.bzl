"""Builds Rust targets for every host platform from Linux, so host-gated code compiles on each OS."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")

visibility(["//cli/os_sys", "//cli/os_sys_core", "//cli/worktree", "//core/quality/tool_sys", "//haskell/private/tools/ghc_musl"])

def _host_build_test_impl(name, visibility, targets):
    tests = []
    for platform in HOST_PLATFORMS:
        build = "{}_{}".format(name, platform)
        platform_transition_filegroup(
            name = build,
            testonly = True,
            srcs = targets,
            target_compatible_with = ["@platforms//os:linux"],
            target_platform = Label("//tools/platforms:" + platform),
        )
        build_test(
            name = build + "_build_test",
            size = "small",
            target_compatible_with = ["@platforms//os:linux"],
            targets = [":" + build],
        )
        tests.append(":" + build + "_build_test")
    native.test_suite(
        name = name,
        tests = tests,
        visibility = visibility,
    )

host_build_test = macro(
    doc = "Builds targets for every host platform.",
    implementation = _host_build_test_impl,
    attrs = {
        "targets": attr.label_list(configurable = False, mandatory = True),
    },
)
