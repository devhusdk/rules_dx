"""The Deno toolchain: the pinned deno executable."""

visibility("public")

def _deno_toolchain_impl(ctx):
    return [platform_common.ToolchainInfo(deno = ctx.file.binary)]

deno_toolchain = rule(
    implementation = _deno_toolchain_impl,
    doc = "A toolchain of javascript:deno_toolchain_type.",
    attrs = {"binary": attr.label(allow_single_file = True, mandatory = True, doc = "The deno executable.")},
)
