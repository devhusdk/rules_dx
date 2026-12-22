"""The crane binary of the resolved rules_oci toolchain."""

visibility("private")

_TOOLCHAIN = "@rules_oci//oci:crane_toolchain_type"

def _crane_impl(ctx):
    return DefaultInfo(files = depset([ctx.toolchains[_TOOLCHAIN].crane_info.binary]))

crane = rule(
    implementation = _crane_impl,
    doc = "Provides the crane binary as a file, for a test that runs its registry.",
    toolchains = [_TOOLCHAIN],
)
