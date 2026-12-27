"""The Go version that each go.mod of a workspace asks for."""

visibility("public")

GoVersionsInfo = provider(
    doc = "The Go versions a workspace asks for.",
    fields = {"versions": "dict: the folder of a go.mod, \"\" for the root, to the version of its go line."},
)

def _go_versions_impl(ctx):
    return [GoVersionsInfo(versions = ctx.attr.versions)]

go_versions = rule(
    implementation = _go_versions_impl,
    doc = "Holds the version of the go line of each go.mod.",
    attrs = {
        "versions": attr.string_dict(doc = "The version by the folder of the go.mod."),
    },
)
