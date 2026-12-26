"""The rules that reach a quality tool through its toolchain, so naming the tool in a BUILD file fetches it only when a build needs it."""

visibility("public")

def tool_resolver(name):
    """Returns the rule that provides the DxQualityToolInfo of the toolchain registered for //config/toolchains:<name>."""
    toolchain = Label("//config/toolchains:" + name)

    def _impl(ctx):
        return [ctx.toolchains[toolchain].tool]

    return rule(
        implementation = _impl,
        doc = "Resolves the toolchain of " + name + ".",
        toolchains = [toolchain],
    )
