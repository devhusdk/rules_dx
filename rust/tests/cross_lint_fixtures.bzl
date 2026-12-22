"""Cross lint binaries over one Rust target for some hosts, run from Linux by the cross lint test."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//rust/private/quality:lint_test.bzl", "cross_lint_binary")
load("//rust/private/quality:target_lint.bzl", "clippy_host")

visibility(["//rust/tests/conformance"])

def cross_lint_fixture(name, target, hosts):
    """Declares name, the cross lint binaries of target for each of hosts, and name_env, their clippy env files in the same order."""
    binaries = []
    for host in hosts:
        binary = "%s_%s" % (name, host)
        cross_lint_binary(
            name = binary,
            testonly = True,
            host = clippy_host(),
            lint_host = host,
            target_compatible_with = ["@platforms//os:linux"],
            targets = [target],
        )
        binaries.append(":" + binary)
    native.filegroup(
        name = name,
        testonly = True,
        srcs = binaries,
    )
    native.filegroup(
        name = name + "_env",
        testonly = True,
        srcs = binaries,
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
