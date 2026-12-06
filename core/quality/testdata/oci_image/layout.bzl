"""A checked-in OCI image layout copied into a tree artifact, as an image rule would produce."""

visibility("private")

def _fixture_oci_layout_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    prefix = ctx.label.package + "/" + ctx.attr.root + "/"
    commands = ["set -eu"]
    for src in ctx.files.srcs:
        rel = src.short_path.removeprefix(prefix)
        commands.append("mkdir -p \"$1/$(dirname {rel})\" && cp {src} \"$1/{rel}\"".format(rel = rel, src = src.path))
    ctx.actions.run_shell(
        inputs = ctx.files.srcs,
        outputs = [out],
        command = "\n".join(commands),
        arguments = [out.path],
        mnemonic = "FixtureOciLayout",
    )
    return [DefaultInfo(files = depset([out]))]

fixture_oci_layout = rule(
    implementation = _fixture_oci_layout_impl,
    attrs = {
        "root": attr.string(mandatory = True, doc = "The package-relative directory the layout files sit under."),
        "srcs": attr.label_list(allow_files = True, mandatory = True),
    },
    doc = "Copies the layout files under root into one OCI layout directory.",
)
