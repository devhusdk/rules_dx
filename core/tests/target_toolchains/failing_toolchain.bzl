"""A toolchain that fails when a build resolves it."""

visibility("private")

def _failing_toolchain_impl(ctx):
    fail(ctx.attr.message)

failing_toolchain = rule(
    implementation = _failing_toolchain_impl,
    doc = "Fails with `message` when analyzed, so only a build that resolves it sees it.",
    attrs = {
        "message": attr.string(doc = "Why no build should resolve it.", mandatory = True),
    },
)
