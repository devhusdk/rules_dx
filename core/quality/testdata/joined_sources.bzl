"""A rule that owns the sources of public library targets and files by class, for test subjects that no public rule fits."""

load("//core/quality:sources.bzl", "QualitySourcesInfo", "quality_sources_info")

visibility(["//core/quality/..."])

def _joined_sources_impl(ctx):
    classes = {}
    for target, class_id in ctx.attr.srcs.items():
        classes[class_id] = classes.get(class_id, []) + target[DefaultInfo].files.to_list()
    for target in ctx.attr.targets:
        for class_id, files in target[QualitySourcesInfo].direct_sources.items():
            classes[class_id] = classes.get(class_id, []) + files.to_list()
    return [
        DefaultInfo(files = depset([f for files in classes.values() for f in files])),
        quality_sources_info(classes, str(ctx.label)),
    ]

joined_sources = rule(
    implementation = _joined_sources_impl,
    doc = "Owns the files and the sources of the targets, without the tools that they carry.",
    attrs = {
        "srcs": attr.label_keyed_string_dict(
            allow_files = True,
            doc = "Files that the test cannot give to the public rule of their language, with their file class.",
        ),
        "targets": attr.label_list(
            doc = "The targets whose sources this target owns.",
            providers = [QualitySourcesInfo],
        ),
    },
)
