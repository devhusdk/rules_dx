"""Python documentation shard aspect."""

load("@rules_py//py:defs.bzl", _PyInfo = "PyInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/python:shard.bzl", "PythonDocsImportsInfo", "python_docs_imports_aspect", "python_owns_package", "python_package_name_ok", "python_shard_action")

visibility(["//core/quality/testdata", "//python/private"])

PYTHON_DOCS_ATTRS = DOCS_ATTRS | {
    "docs_style": attr.string(default = "google", values = ["google", "numpy", "sphinx"], doc = "Docstring convention of the API reference."),
}

def _python_docs_shard(target, ctx):
    if _PyInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    package = docs_package(ctx)
    if not python_package_name_ok(package):
        return None
    if not docs_option(ctx, "package", "") and not python_owns_package(getattr(ctx.rule.files, "srcs", []), target[PythonDocsImportsInfo].roots, package):
        return None
    return python_shard_action(ctx, target[_PyInfo], package, docs_option(ctx, "style", "google"), "_dx_docs/" + ctx.label.name, ctx.executable._py_driver, ctx.executable._py_extract, ctx.label)

def _real_python_docs_aspect_impl(target, ctx):
    action = _python_docs_shard(target, ctx)
    if not action:
        return []
    return docs_shard_groups(ctx, action.shard, {"griffe_json": depset([action.json]), "srcs_manifest": depset([action.manifest])})

real_python_docs_aspect = aspect(
    implementation = _real_python_docs_aspect_impl,
    doc = "Puts the Python docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("python"),
    attrs = {
        "_py_driver": attr.label(
            cfg = "exec",
            default = Label("//core/quality/tools/python:griffe_dump"),
            executable = True,
        ),
        "_py_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:python_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    requires = [python_docs_imports_aspect],
)

python_library_docs = docs_rule(real_python_docs_aspect)
