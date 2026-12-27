"""OCaml documentation shard aspect."""

load("//core/quality:sources.bzl", "language_helper_admits")
load("//ocaml/private:providers.bzl", _OCamlCmtInfo = "OCamlCmtInfo")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/ocaml:shard.bzl", "ODOC_CONFIG", "ocaml_odoc_available", "ocaml_shard_action", "ocaml_typed_trees")

visibility(["//core/quality/testdata", "//ocaml/private"])

OCAML_DOCS_ATTRS = DOCS_ATTRS | {"docs_config": attr.string(doc = "Configuration identity recorded on every symbol of the API reference; defaults to the odoc version.")}

def _ocaml_docs_shard(target, ctx):
    if _OCamlCmtInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    if not ocaml_odoc_available(ctx.attr._odoc):
        return None
    trees = ocaml_typed_trees(target[_OCamlCmtInfo])
    if not trees:
        return None
    return ocaml_shard_action(ctx, trees, docs_package(ctx), docs_option(ctx, "config", ODOC_CONFIG), "_dx_docs/" + ctx.label.name, ctx.executable._odoc, ctx.executable._ocaml_extract)

def _real_ocaml_docs_aspect_impl(target, ctx):
    action = _ocaml_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_ocaml_docs_aspect = aspect(
    implementation = _real_ocaml_docs_aspect_impl,
    doc = "Puts the OCaml docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("ocaml"),
    attrs = {
        "_ocaml_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:ocaml_extract"),
            executable = True,
        ),
        "_odoc": attr.label(
            cfg = "exec",
            default = Label("//tools/docs/ocaml:odoc_tool"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
)

ocaml_library_docs = docs_rule(real_ocaml_docs_aspect)
