"""Feature flags that follow toolchain resolution, so target_compatible_with can need a toolchain."""

visibility(["//cc/...", "//core/...", "//cuda/...", "//msix/..."])

def _toolchain_flag_impl(ctx):
    resolved = ctx.toolchains[ctx.attr._toolchain_type.label] != None
    return [config_common.FeatureFlagInfo(value = "true" if resolved else "false")]

def toolchain_flag_rule(toolchain_type):
    """Returns a rule whose feature flag is `true` when a toolchain of `toolchain_type` resolves for the target and `false` otherwise."""
    return rule(
        implementation = _toolchain_flag_impl,
        doc = "Reports whether a toolchain of one type resolves on any registered execution platform.",
        attrs = {"_toolchain_type": attr.label(default = toolchain_type)},
        toolchains = [config_common.toolchain_type(toolchain_type, mandatory = False)],
    )
