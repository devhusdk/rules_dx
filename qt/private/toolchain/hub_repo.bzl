"""The cached Qt hub repository: writes rendered files and downloads nothing."""

visibility("private")

def qt_hub_impl(rctx):
    rctx.file("REPO.bazel", "")
    for path, content in rctx.attr.files.items():
        rctx.file(path, content)
    return rctx.repo_metadata(reproducible = True)

qt_hub = repository_rule(
    implementation = qt_hub_impl,
    doc = "Writes the rendered Qt hub files into a repository that downloads nothing.",
    attrs = {
        "files": attr.string_dict(doc = "Repository path to file content."),
    },
)
