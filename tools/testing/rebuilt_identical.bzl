"""A test that builds a target in two configurations and compares the bytes of the outputs."""

load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")

_ACTION_ENV = "//command_line_option:action_env"

_VARIANTS = ("first", "second")

def _split_impl(_settings, _attr):
    return {
        "first": {_ACTION_ENV: ["TZ=UTC"]},
        "second": {_ACTION_ENV: ["TZ=America/New_York"]},
    }

_split = transition(
    implementation = _split_impl,
    inputs = [],
    outputs = [_ACTION_ENV],
)

def _root(ctx, variant):
    """Returns the runfiles directory, below the workspace, that holds the outputs of variant."""
    return "/".join([part for part in (ctx.label.package, ctx.label.name + "_" + variant) if part])

def _impl(ctx):
    symlinks = {}
    lines = []
    for variant in _VARIANTS:
        root = _root(ctx, variant)
        for f in ctx.split_attr.target[variant][DefaultInfo].files.to_list():
            name = f.short_path.removeprefix("../")
            symlinks[root + "/" + name] = f
            lines.append("\t".join([variant, runfiles_path(ctx.workspace_name, root + "/" + name), name]))
    files = ctx.actions.declare_file(ctx.label.name + ".files")
    ctx.actions.write(files, "\n".join(lines) + "\n")
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    runfiles = ctx.runfiles(files = [files], symlinks = symlinks).merge(ctx.attr._check[0][DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo({"DX_REBUILT_IDENTICAL_FILES": rlocation_path(ctx, files)}),
    ]

rebuilt_identical_test = rule(
    implementation = _impl,
    doc = "Builds target twice, each time in its own sandbox and output tree, and fails when the outputs differ.",
    test = True,
    attrs = {
        "target": attr.label(mandatory = True, cfg = _split, doc = "Target whose outputs must not depend on where or when it is built."),
        "_check": attr.label(
            default = "//tools/testing:rebuilt_identical_check",
            executable = True,
            cfg = no_coverage_transition,
            doc = "Compares the outputs of both builds.",
        ),
        "_windows_os": windows_os_attr(),
    },
)
