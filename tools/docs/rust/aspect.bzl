"""Rust documentation shard aspect."""

load("@rules_rust//rust:defs.bzl", _rust_common = "rust_common")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")
load(":shard.bzl", "RUSTDOC_TOOLCHAIN_TYPE", "rust_doc_inputs_aspect", "rust_shard_action")

visibility(["//core/quality/testdata", "//rust/private"])

RUST_DOCS_ATTRS = DOCS_ATTRS

_RUST_DOCS_TOOLCHAIN = str(Label("@rules_rust//rust:toolchain_type"))
_CC_DOCS_TOOLCHAIN = "@bazel_tools//tools/cpp:toolchain_type"

_DOCUMENTED_CRATE_TYPES = ("cdylib", "lib", "rlib", "staticlib")

def _library_crate(target):
    """Returns the crate of a library, which a shared or static library carries only as a test crate, or None."""
    if _rust_common.crate_info in target:
        crate = target[_rust_common.crate_info]
    elif _rust_common.test_crate_info in target:
        crate = target[_rust_common.test_crate_info].crate
    else:
        return None
    return crate if crate.type in _DOCUMENTED_CRATE_TYPES and not crate.is_test else None

def _rust_docs_shard(target, ctx):
    crate = _library_crate(target)
    if not crate or DocsShardInfo in target:
        return None
    if not all([ctx.toolchains[t] for t in [_RUST_DOCS_TOOLCHAIN, _CC_DOCS_TOOLCHAIN]]):
        return None
    return rust_shard_action(ctx, target, crate, docs_option(ctx, "package", ""), "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._extract).files_to_run)

def _real_rust_docs_aspect_impl(target, ctx):
    shard = _rust_docs_shard(target, ctx)
    if not shard:
        return []
    return docs_shard_groups(ctx, shard.shard, shard.outputs, shard.package)

real_rust_docs_aspect = aspect(
    implementation = _real_rust_docs_aspect_impl,
    doc = "Puts the Rust docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("rust"),
    attrs = {
        "_extract": helper_attr("rust_extract"),
        "_process_wrapper": attr.label(
            default = Label("@rules_rust//util/process_wrapper"),
            cfg = "exec",
            executable = True,
        ),
        "_error_format": attr.label(default = Label("@rules_rust//rust/settings:error_format")),
    },
    fragments = ["cpp"],
    requires = [rust_doc_inputs_aspect],
    toolchains = [
        config_common.toolchain_type(toolchain_type, mandatory = False)
        for toolchain_type in [_RUST_DOCS_TOOLCHAIN, _CC_DOCS_TOOLCHAIN, RUSTDOC_TOOLCHAIN_TYPE]
    ],
)

rust_library_docs = docs_rule(real_rust_docs_aspect)
