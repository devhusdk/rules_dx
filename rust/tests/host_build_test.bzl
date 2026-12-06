"""Builds and lints Rust targets for every host platform from Linux, so host-gated code compiles and passes clippy on each OS."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//rust/private/quality:host.bzl", "CLIPPY_CANONICAL_HOST")
load("//rust/private/quality:lint_test.bzl", "cross_lint_test")
load("//rust/private/quality:target_lint.bzl", "clippy_debt")

HOST_ONLY = {
    "@@//cli/os_sys:dx_os_sys_test": {
        "macos_arm64": "blake3, a dev dependency through dx_digest, runs a cc-rs build script that cannot archive C for this host from Linux: the minimal LLVM toolchain has no llvm-libtool-darwin",
        "macos_x86_64": "blake3, a dev dependency through dx_digest, runs a cc-rs build script that cannot archive C for this host from Linux: the minimal LLVM toolchain has no llvm-libtool-darwin",
        "windows_arm64": "blake3, a dev dependency through dx_digest, runs a cc-rs build script that cannot archive C for this host from Linux: msvc_lib is not in the build-script sandbox",
        "windows_x86_64": "blake3, a dev dependency through dx_digest, runs a cc-rs build script that cannot archive C for this host from Linux: msvc_lib is not in the build-script sandbox",
    },
}

def _cross_hosts(label):
    skipped = HOST_ONLY.get(str(label), {})
    return [platform for platform in HOST_PLATFORMS if platform not in skipped]

def _host_build_test_impl(name, visibility, targets):
    tests = []
    for platform in HOST_PLATFORMS:
        build = "{}_{}".format(name, platform)
        platform_transition_filegroup(
            name = build,
            testonly = True,
            srcs = [target for target in targets if platform in _cross_hosts(target)],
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
        for target in targets:
            if platform not in _cross_hosts(target):
                continue
            key = "{}:{}".format(target.package, target.name)
            lint = "{}_{}_{}_clippy_test".format(name, target.name, platform)
            cross_lint_test(
                name = lint,
                size = "small",
                canonical_host = CLIPPY_CANONICAL_HOST,
                debt = clippy_debt(key),
                debt_key = key,
                host = platform,
                platform = Label("//tools/platforms:" + platform),
                target_compatible_with = ["@platforms//os:linux"],
                targets = [target],
            )
            tests.append(":" + lint)
    native.test_suite(
        name = name,
        tests = tests,
        visibility = visibility,
    )

host_build_test = macro(
    doc = "Builds and lints targets for every host platform; HOST_ONLY lists the target and platform pairs that cannot cross-build, with the reason.",
    implementation = _host_build_test_impl,
    attrs = {
        "targets": attr.label_list(configurable = False, mandatory = True),
    },
)
