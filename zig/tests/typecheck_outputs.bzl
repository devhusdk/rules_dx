"""Exposes what `dx typecheck` writes for Zig targets to tests."""

load("//zig/private/quality:zig.bzl", "real_zig_typecheck_aspect")

visibility("private")

_WORKSPACE = "//config:workspace"

def _zig_on_impl(_settings, _attr):
    return {_WORKSPACE: "//core/quality/tests/fixtures/consumer_policy:shared_policy"}

_zig_on = transition(
    implementation = _zig_on_impl,
    inputs = [],
    outputs = [_WORKSPACE],
)

def _typecheck_outputs_impl(ctx):
    return [DefaultInfo(files = depset(transitive = [
        getattr(target[OutputGroupInfo], ctx.attr.group, depset())
        for target in ctx.attr.targets
    ]))]

typecheck_outputs = rule(
    implementation = _typecheck_outputs_impl,
    doc = "Carries one output group of the Zig typecheck aspect on targets.",
    attrs = {
        "group": attr.string(mandatory = True, doc = "Output group to carry."),
        "targets": attr.label_list(
            mandatory = True,
            aspects = [real_zig_typecheck_aspect],
            cfg = _zig_on,
            doc = "Targets to typecheck.",
        ),
    },
)
