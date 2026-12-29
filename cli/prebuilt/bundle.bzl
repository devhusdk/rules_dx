"""Runs a downloaded Python tool bundle with the pinned interpreter that all bundles share."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")

visibility("public")

def _dx_bundle_tool_impl(ctx):
    mains = [src for src in ctx.files.srcs if src.owner.name == ctx.attr.main]
    if len(mains) != 1:
        fail("{}: the bundle has no {}".format(ctx.label, ctx.attr.main))
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join([
        "program=" + rlocation_path(ctx, ctx.file._interpreter),
        "arg=-I",
        "arg=-B",
        "arg=-Xutf8",
        "path=" + rlocation_path(ctx, mains[0]),
    ]) + "\n")
    runfiles = ctx.runfiles(
        files = [ctx.file._interpreter],
        transitive_files = depset(transitive = [target.files for target in ctx.attr.srcs + [ctx.attr._interpreter_files]]),
    )
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles.merge(launcher_runfiles))]

dx_bundle_tool = rule(
    implementation = _dx_bundle_tool_impl,
    doc = "Runs the main script of one bundle, which imports the wheels beside it.",
    executable = True,
    attrs = dict({
        "main": attr.string(doc = "The script's path in the bundle, such as site-packages/yamllint_main.py.", mandatory = True),
        "srcs": attr.label_list(doc = "The bundle's files, from the root package of its archive repo.", allow_files = True, mandatory = True),
        "_interpreter": attr.label(default = "//python:tool_interpreter", allow_single_file = True),
        "_interpreter_files": attr.label(default = "//python:tool_interpreter_files"),
    }, **NATIVE_LAUNCHER_ATTRS),
)
