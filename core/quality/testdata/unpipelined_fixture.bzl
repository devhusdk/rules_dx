"""Builds a Rust crate without pipelined compilation while its dependents keep the shared exec configuration."""

load("@rules_rust//rust:defs.bzl", "rust_common")

visibility("private")

_PIPELINED = str(Label("@rules_rust//rust/settings:pipelined_compilation"))

def _unpipelined_impl(_settings, _attr):
    return {_PIPELINED: False}

_unpipelined = transition(
    implementation = _unpipelined_impl,
    inputs = [],
    outputs = [_PIPELINED],
)

def _unpipelined_fixture_impl(ctx):
    """Forwards the crate built with pipelining off."""
    upstream = ctx.attr.upstream[0]
    return [
        upstream[DefaultInfo],
        upstream[OutputGroupInfo],
        upstream[rust_common.crate_info],
        upstream[rust_common.dep_info],
    ]

unpipelined_fixture = rule(
    implementation = _unpipelined_fixture_impl,
    doc = "Forwards a Rust crate built with pipelined compilation off.",
    attrs = {
        "srcs": attr.label_list(doc = "The crate sources.", allow_files = True),
        "upstream": attr.label(doc = "The Rust crate.", mandatory = True, cfg = _unpipelined, providers = [rust_common.crate_info]),
    },
    provides = [DefaultInfo, OutputGroupInfo, rust_common.crate_info, rust_common.dep_info],
)
