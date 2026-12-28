"""Perl programs that load shared objects."""

visibility(["//perl/private/tools"])

_XS = str(Label("//perl:xs"))

def _xs_on_impl(_settings, _attr):
    return {_XS: True}

_xs_on = transition(
    implementation = _xs_on_impl,
    inputs = [],
    outputs = [_XS],
)

def _xs_binary_impl(ctx):
    binary = ctx.attr.binary[DefaultInfo]
    source = binary.files_to_run.executable
    program = ctx.actions.declare_file(ctx.label.name + (".bat" if source.extension == "bat" else ""))
    ctx.actions.symlink(output = program, target_file = source, is_executable = True)
    return [DefaultInfo(
        executable = program,
        files = depset([program]),
        runfiles = ctx.runfiles([program]).merge(binary.default_runfiles),
    )]

xs_binary = rule(
    implementation = _xs_binary_impl,
    doc = "Runs a perl_binary on the Perl that can load shared objects, whatever the value of the xs flag.",
    cfg = _xs_on,
    executable = True,
    attrs = {
        "binary": attr.label(executable = True, cfg = "target", mandatory = True, doc = "The perl_binary."),
    },
)
