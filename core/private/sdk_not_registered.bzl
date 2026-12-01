"""The toolchain a build resolves when it names an SDK no registered toolchain serves."""

visibility("//...")

def _sdk_not_registered_impl(ctx):
    fail(ctx.attr.message)

sdk_not_registered = rule(
    implementation = _sdk_not_registered_impl,
    doc = "Fails with `message` when analyzed, so only a build that resolves it sees it.",
    attrs = {
        "message": attr.string(doc = "What is wrong and which toolchains to register.", mandatory = True),
    },
)
