"""The cached repository rule that writes the BUILD files of the C and C++ toolchain hub."""

visibility(["//cc/..."])

def _cc_hub_impl(rctx):
    for path, content in rctx.attr.files.items():
        rctx.file(path, content)
    return rctx.repo_metadata(reproducible = True)

cc_hub = repository_rule(
    implementation = _cc_hub_impl,
    doc = "Writes the BUILD files of the C and C++ toolchain hub.",
    attrs = {"files": attr.string_dict(mandatory = True, doc = "BUILD file content of the hub by path.")},
)
