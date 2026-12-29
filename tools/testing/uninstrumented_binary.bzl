"""Carries one fake tool built without coverage, for a test whose subject runs it with an environment that names no profile file."""

load("//core:no_coverage.bzl", "no_coverage_transition")

visibility(["//cli/cli/tests/fake_generate"])

def _uninstrumented_binary_impl(ctx):
    info = ctx.attr.binary[DefaultInfo]
    return [DefaultInfo(files = info.files, runfiles = info.default_runfiles)]

uninstrumented_binary = rule(
    implementation = _uninstrumented_binary_impl,
    cfg = no_coverage_transition,
    doc = "Carries one binary built without coverage.",
    attrs = {
        "binary": attr.label(
            cfg = "target",
            executable = True,
            mandatory = True,
            doc = "Binary a test runs as a child.",
        ),
    },
)
