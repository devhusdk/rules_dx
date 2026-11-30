"""The gazelle runners of `//dx:generate` and `//dx:generate_check`."""

visibility(["//dx/...", "//tools/..."])

GENERATE_EXCLUDES = [
    "-exclude=.dx",
    "-exclude=**/node_modules",
]

def gazelle_args(mode, extra_args):
    """Returns the arguments that `bazel run` passes to gazelle before the caller's own."""
    defaults = ["-mode", mode] if mode else []
    return ["update", "-bzlmod"] + defaults + extra_args

def _dx_gazelle_run_impl(ctx):
    gazelle = ctx.executable.gazelle
    runner = ctx.actions.declare_file(ctx.label.name + ("." + gazelle.extension if gazelle.extension else ""))
    ctx.actions.symlink(output = runner, target_file = gazelle, is_executable = True)
    runfiles = ctx.runfiles(files = [runner]).merge(ctx.attr.gazelle[DefaultInfo].default_runfiles)
    return [DefaultInfo(executable = runner, runfiles = runfiles)]

_dx_gazelle_run = rule(
    implementation = _dx_gazelle_run_impl,
    attrs = {
        "gazelle": attr.label(mandatory = True, executable = True, cfg = "target", doc = "The gazelle binary."),
    },
    executable = True,
    doc = "Runs the gazelle binary itself with its arguments in `args`, so running it needs no launcher, shell or Go SDK.",
)

def dx_generate(name, mode = None, visibility = None):
    """A gazelle run target over the dx languages."""
    _dx_gazelle_run(
        name = name,
        gazelle = "@dx_gazelle//:gazelle",
        args = gazelle_args(mode, GENERATE_EXCLUDES),
        visibility = visibility,
    )
