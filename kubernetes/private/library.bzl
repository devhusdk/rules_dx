"""The kubernetes_library rule."""

load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/quality:sources.bzl", "SCHEMAS_ATTRS")
load("//kubernetes/private/quality:checks.bzl", "KUBERNETES_SOURCE_SPECS")

visibility("private")

def _kubernetes_library_impl(ctx):
    return [
        DefaultInfo(files = depset(
            ctx.files.srcs,
            transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
        )),
        dx_quality_sources(ctx.files.srcs, KUBERNETES_SOURCE_SPECS, str(ctx.label)),
    ]

kubernetes_library = rule(
    implementation = _kubernetes_library_impl,
    doc = "Owns the Kubernetes manifests of one package for dx lint (kubeconform).",
    attrs = SCHEMAS_ATTRS | {
        "srcs": attr.label_list(
            allow_files = [".yaml", ".yml", ".json"],
            doc = "Kubernetes manifest files of this package; every document needs apiVersion and kind.",
        ),
        "deps": attr.label_list(providers = [DefaultInfo], doc = "Other manifest libraries this package depends on."),
    },
)
