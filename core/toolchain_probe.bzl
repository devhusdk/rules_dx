"""A stand-in toolchain that carries its name without the files of the toolchain it stands in for."""

visibility("public")

def _toolchain_probe_impl(ctx):
    return [platform_common.ToolchainInfo(probe = ctx.attr.toolchain)]

toolchain_probe = rule(
    implementation = _toolchain_probe_impl,
    doc = "Stands in for one toolchain of a render_probe_hub hub, so a resolution test analyses none of its files.",
    attrs = {"toolchain": attr.string(mandatory = True, doc = "Name of the toolchain in its hub.")},
)
