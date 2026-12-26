"""A rule that owns the sources of several public library targets, for tests of targets with more than one file class."""

load("//core/quality:sources.bzl", "QualitySourcesInfo", "quality_sources_info")

visibility(["//core/quality/..."])

def _joined_sources_impl(ctx):
    classes = {"github_workflow": ctx.files.workflows}
    for target in ctx.attr.targets:
        for class_id, files in target[QualitySourcesInfo].direct_sources.items():
            classes[class_id] = classes.get(class_id, []) + files.to_list()
    return [
        DefaultInfo(files = depset([f for files in classes.values() for f in files])),
        quality_sources_info(classes, str(ctx.label)),
    ]

joined_sources = rule(
    implementation = _joined_sources_impl,
    doc = "Owns the sources of the targets, without the tools that they carry.",
    attrs = {
        "targets": attr.label_list(
            doc = "The targets whose sources this target owns.",
            providers = [QualitySourcesInfo],
        ),
        "workflows": attr.label_list(
            allow_files = [".yaml", ".yml"],
            doc = "GitHub workflow files outside the workflow folder of the repository.",
        ),
    },
)
