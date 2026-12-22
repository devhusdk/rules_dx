"""The check a platform runs over the program a wrapper links for it."""

visibility(["//apple/...", "//cc/...", "//core/...", "//rust/...", "//swift/..."])

BINARY_CHECK_TOOLCHAIN_TYPE = Label("//core/exec:binary_check_toolchain_type")

def binary_check_toolchains():
    """Returns the toolchains a forward rule needs to check its program; a platform without a registered check runs none."""
    return [config_common.toolchain_type(BINARY_CHECK_TOOLCHAIN_TYPE, mandatory = False)]

def binary_check(ctx, binary):
    """Checks a linked program for the target platform and returns the reports, or [] when the platform has no check."""
    toolchain = ctx.toolchains[BINARY_CHECK_TOOLCHAIN_TYPE] if BINARY_CHECK_TOOLCHAIN_TYPE in ctx.toolchains else None
    if toolchain == None:
        return []
    report = ctx.actions.declare_file(ctx.label.name + ".binary_check.txt")
    toolchain.check(ctx.actions, report, binary)
    return [report]
