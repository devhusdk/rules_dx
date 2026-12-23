"""Cross lint binaries over one Rust target for every host, run from Linux by the cross lint test."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//rust/private/quality:lint_test.bzl", "cross_lint_binary")
load("//rust/private/quality:target_lint.bzl", "cross_lint_targets")

visibility(["//rust/tests/conformance"])

def cross_lint_fixture(name, target, target_compatible_with = None):
    """Declares name, the cross lint binary of target for every host, and name_env, its clippy env file; target_compatible_with is that of target."""
    cross_lint_binary(
        name = name,
        testonly = True,
        platforms = HOST_PLATFORMS,
        target_compatible_with = ["@platforms//os:linux"],
        targets = cross_lint_targets(name, target, target_compatible_with),
    )
    native.filegroup(
        name = name + "_env",
        testonly = True,
        srcs = [":" + name],
        output_group = "clippy_env",
    )

def _cross_lint_absent_impl(ctx):
    if ctx.attr._cross_lint[BuildSettingInfo].value:
        fail("{} is a runtime input that the per-host lint must not analyze".format(ctx.label))
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "")
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles([out]))]

cross_lint_absent = rule(
    implementation = _cross_lint_absent_impl,
    doc = "A runtime input whose analysis fails under the per-host lint transition, as one that needs a toolchain the lint host lacks does.",
    attrs = {
        "_cross_lint": attr.label(default = "//rust/private/quality:cross_lint"),
    },
)
