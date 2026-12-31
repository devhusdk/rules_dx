"""Runs nvcc on Windows with front ends that know the headers of the toolchain from the ones of the user."""

visibility("private")

def _msvc_launcher_impl(ctx):
    dx = ctx.executable._dx
    links = []
    for name in ["dx-nvcc", "cicc", "cudafe++"]:
        link = ctx.actions.declare_file("{}/{}{}".format(ctx.label.name, name, dx.basename[len(dx.basename.removesuffix(".exe")):]))
        ctx.actions.symlink(output = link, target_file = dx, is_executable = True)
        links.append(link)
    return [DefaultInfo(executable = links[0], files = depset(links))]

msvc_launcher = rule(
    implementation = _msvc_launcher_impl,
    doc = "Links dx as the launcher of nvcc, next to the cicc and cudafe++ that nvcc runs instead of its own.",
    executable = True,
    attrs = {
        "_dx": attr.label(default = Label("@dx_prebuilt//dx:nvcc_msvc"), executable = True, cfg = "target"),
    },
)
