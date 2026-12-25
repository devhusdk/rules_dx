"""A crate that coverage leaves out of every target that depends on it."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:no_coverage.bzl", "no_coverage_transition")

visibility("private")

def _uninstrumented_crate_impl(ctx):
    upstream = ctx.attr.upstream[0]
    return [
        upstream[DefaultInfo],
        upstream[rust_common.crate_info],
        upstream[rust_common.dep_info],
        coverage_common.instrumented_files_info(ctx),
    ]

uninstrumented_crate = rule(
    implementation = _uninstrumented_crate_impl,
    doc = "Forwards a Rust library built without coverage and reports no instrumented files, so its sources are not coverage sources of a dependent.",
    attrs = {
        "upstream": attr.label(
            doc = "The Rust library to forward.",
            cfg = no_coverage_transition,
            mandatory = True,
            providers = [rust_common.crate_info, rust_common.dep_info],
        ),
    },
    provides = [rust_common.crate_info, rust_common.dep_info, InstrumentedFilesInfo],
)
