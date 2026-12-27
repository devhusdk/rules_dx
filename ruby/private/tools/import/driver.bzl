"""Ruby scripts on the pinned interpreter, started by the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")

visibility(["//ruby/private/tools/import"])

_RUBY_TOOLCHAIN = "@rules_ruby//ruby:toolchain_type"

def _ruby_driver_impl(ctx):
    toolchain = ctx.toolchains[_RUBY_TOOLCHAIN]
    driver = ctx.file.driver
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join([
        "program=" + rlocation_path(ctx, toolchain.ruby),
        "path=" + rlocation_path(ctx, driver),
    ]) + "\n")
    return [DefaultInfo(
        executable = launcher,
        files = depset([launcher]),
        runfiles = launcher_runfiles.merge(ctx.runfiles(files = [driver, toolchain.ruby] + list(toolchain.files))),
    )]

ruby_driver = rule(
    implementation = _ruby_driver_impl,
    doc = "Runs one Ruby script with the default gems of the pinned Ruby and no shell.",
    attrs = dict({
        "driver": attr.label(allow_single_file = [".rb"], mandatory = True, doc = "The script."),
    }, **NATIVE_LAUNCHER_ATTRS),
    executable = True,
    toolchains = [_RUBY_TOOLCHAIN],
)
