"""The translate-c cache of the resolved Zig toolchain, as a test input."""

visibility("private")

def _impl(ctx):
    cache = ctx.toolchains["@rules_zig//zig:toolchain_type"].zigtoolchaininfo.translate_c_cache
    return [DefaultInfo(files = depset([cache]), runfiles = ctx.runfiles(files = [cache]))]

translate_c_cache = rule(
    implementation = _impl,
    doc = "Forwards the translate-c cache of the Zig toolchain.",
    toolchains = ["@rules_zig//zig:toolchain_type"],
)
