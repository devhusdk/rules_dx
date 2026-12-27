"""Ruby scripts on the pinned interpreter, started by the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "script_launcher")

visibility(["//ruby/private/tools/import"])

_RUBY_TOOLCHAIN = "@rules_ruby//ruby:toolchain_type"

def _ruby_driver_impl(ctx):
    toolchain = ctx.toolchains[_RUBY_TOOLCHAIN]
    return [script_launcher(ctx, toolchain.ruby, ctx.file.driver, depset(toolchain.files))]

ruby_driver = rule(
    implementation = _ruby_driver_impl,
    doc = "Runs one Ruby script with the default gems of the pinned Ruby and no shell.",
    attrs = dict({
        "driver": attr.label(allow_single_file = [".rb"], mandatory = True, doc = "The script."),
    }, **NATIVE_LAUNCHER_ATTRS),
    executable = True,
    toolchains = [_RUBY_TOOLCHAIN],
)
