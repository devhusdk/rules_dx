"""Rust API reference shard rule."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")
load("//tools/docs/rust:aspect.bzl", "real_rust_docs_aspect")

visibility(["//..."])

def _rust_docs_impl(ctx):
    library = ctx.attr.library
    shards = library[OutputGroupInfo].dx_docs_shards.to_list() if "dx_docs_shards" in library[OutputGroupInfo] else []
    if len(shards) != 1:
        fail("rust_docs {}: {} is not a Rust library that rustdoc can document here".format(ctx.label, library.label))
    return [
        DefaultInfo(files = depset(shards)),
        DocsShardInfo(language = "rust", package = library[rust_common.crate_info].name, shard = shards[0]),
    ]

rust_docs = rule(
    doc = "Converts one Rust library's public API into a DocIr shard.",
    implementation = _rust_docs_impl,
    attrs = {
        "library": attr.label(mandatory = True, aspects = [real_rust_docs_aspect], providers = [rust_common.crate_info], doc = "The documented Rust library."),
    },
    provides = [DocsShardInfo],
)
