"""Stand-in for a C++ toolchain that cannot be used."""

visibility("public")

GCC_REASON = "The pinned GCC runs on and builds for Linux x86_64 and Linux arm64 only"

GCC_UNSUPPORTED = "--@rules_dx//cc:compiler=gcc has no GCC toolchain for this exec and target platform. Reason: " + GCC_REASON + ". Drop the flag to use LLVM."

def _cc_toolchain_unavailable_impl(ctx):
    fail(ctx.attr.error)

cc_toolchain_unavailable = rule(
    implementation = _cc_toolchain_unavailable_impl,
    doc = "Fails the build with the reason the C++ toolchain is unavailable.",
    attrs = {
        "error": attr.string(mandatory = True, doc = "Why the toolchain is unavailable."),
    },
)
