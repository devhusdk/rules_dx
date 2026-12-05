"""A `rust_toolchain` that links with its own `rust-lld` when nothing sets a linker preference."""

def _rust_lld_toolchain_impl(ctx):
    toolchain = ctx.attr.toolchain
    info = toolchain[platform_common.ToolchainInfo]
    providers = [toolchain[platform_common.TemplateVariableInfo]]
    if info.linker_preference != None or info.linker_type != "direct":
        return [info] + providers
    fields = {field: getattr(info, field) for field in dir(info)}
    fields["linker_preference"] = "rust"
    return [platform_common.ToolchainInfo(**fields)] + providers

rust_lld_toolchain = rule(
    implementation = _rust_lld_toolchain_impl,
    doc = "Forwards `toolchain`, with `linker_preference = \"rust\"` when it has a direct linker and no preference.",
    attrs = {
        "toolchain": attr.label(
            doc = "The wrapped `rust_toolchain`.",
            mandatory = True,
            providers = [platform_common.ToolchainInfo],
        ),
    },
)
