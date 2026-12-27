"""Python API reference shards read statically by the pinned griffe."""

load("@rules_py//py:defs.bzl", "PyInfo")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")
load("//tools/docs/python:shard.bzl", "python_shard_action")

visibility(["//..."])

def _python_docs_impl(ctx):
    package = ctx.attr.package or ctx.attr.library.label.name
    action = python_shard_action(
        ctx,
        ctx.attr.library[PyInfo],
        package,
        ctx.attr.docstyle,
        ctx.label.name,
        ctx.executable._driver,
        ctx.executable._extract,
        ctx.attr.library.label,
    )
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(griffe_json = depset([action.json]), srcs_manifest = depset([action.manifest])),
        DocsShardInfo(language = "python", package = package, shard = action.shard),
    ]

python_docs = rule(
    doc = "Converts one Python package's public API into a DocIr shard.",
    implementation = _python_docs_impl,
    attrs = {
        "docstyle": attr.string(default = "google", values = ["google", "numpy", "sphinx"], doc = "Docstring convention griffe parses."),
        "library": attr.label(mandatory = True, providers = [PyInfo], doc = "The documented Python library."),
        "package": attr.string(doc = "Top-level package to document; defaults to the name of library."),
        "_driver": attr.label(
            cfg = "exec",
            default = Label("//core/quality/tools/python:griffe_dump"),
            executable = True,
        ),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:python_extract"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)
