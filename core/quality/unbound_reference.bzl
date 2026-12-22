"""Stands in for a file that a tool config names and that no action can read."""

visibility("public")

def _fail_with(message):
    fail(message)

def _unbound_reference_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    content = ctx.actions.args()
    content.add_all([ctx.attr.message], map_each = _fail_with)
    ctx.actions.write(out, content, mnemonic = "DxUnboundReference")
    return [DefaultInfo(files = depset([out]))]

unbound_reference = rule(
    implementation = _unbound_reference_impl,
    doc = "A file whose action fails with `message`, so only an action that reads the file fails.",
    attrs = {
        "message": attr.string(doc = "The error the action prints.", mandatory = True),
    },
)
