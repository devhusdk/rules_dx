"""Perl scripts on the pinned interpreter, started by the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "script_launcher")

visibility(["//perl/private/tools/import"])

_PERL_TOOLCHAIN = "@rules_perl//perl:toolchain_type"

def _perl_driver_impl(ctx):
    runtime = ctx.toolchains[_PERL_TOOLCHAIN].perl_runtime
    return [script_launcher(ctx, runtime.interpreter, ctx.file.driver, runtime.runtime)]

perl_driver = rule(
    implementation = _perl_driver_impl,
    doc = "Runs one Perl script with the core modules of the pinned Perl and no shell.",
    attrs = dict({
        "driver": attr.label(allow_single_file = [".pl"], mandatory = True, doc = "The script."),
    }, **NATIVE_LAUNCHER_ATTRS),
    executable = True,
    toolchains = [_PERL_TOOLCHAIN],
)
