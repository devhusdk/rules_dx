"""Builds Rust targets for every host platform from Linux, so host-gated code compiles on each OS."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")

def _host_build_test_impl(name, visibility, targets):
    builds = []
    for platform in HOST_PLATFORMS:
        build = "{}_{}".format(name, platform)
        platform_transition_filegroup(
            name = build,
            testonly = True,
            srcs = targets,
            target_compatible_with = ["@platforms//os:linux"],
            target_platform = Label("//tools/platforms:" + platform),
        )
        builds.append(":" + build)
    build_test(
        name = name,
        size = "small",
        target_compatible_with = ["@platforms//os:linux"],
        targets = builds,
        visibility = visibility,
    )

host_build_test = macro(
    doc = "Builds targets for every host platform and passes when all of them compile.",
    implementation = _host_build_test_impl,
    attrs = {
        "targets": attr.label_list(configurable = False, mandatory = True),
    },
)
