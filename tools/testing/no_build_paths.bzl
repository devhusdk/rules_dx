"""A test that fails when the outputs of a target name the directory they were built in."""

load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")

visibility(["//d/tests", "//ocaml/tests/fixtures/runtime", "//ruby/tests", "//tools/docs/dotnet/fixture/csharp", "//tools/docs/elixir/fixture", "//tools/docs/python/fixture", "//tools/docs/typescript/fixture"])

def _files(target, groups):
    if not groups:
        return target[DefaultInfo].files.to_list()
    return [f for group in groups for f in getattr(target[OutputGroupInfo], group).to_list()]

def _impl(ctx):
    files = [f for target in ctx.attr.targets for f in _files(target, ctx.attr.output_groups)]
    manifest = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(manifest, "\n".join([rlocation_path(ctx, f) for f in files]))
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    return [
        DefaultInfo(
            executable = executable,
            runfiles = ctx.runfiles(files = files + [manifest]).merge(ctx.attr._check[0][DefaultInfo].default_runfiles),
        ),
        RunEnvironmentInfo({"DX_NO_BUILD_PATHS_MANIFEST": rlocation_path(ctx, manifest)}),
    ]

no_build_paths_test = rule(
    implementation = _impl,
    doc = "Fails when an output file of the targets contains an execroot, sandbox, output base or repository cache entry path.",
    test = True,
    attrs = {
        "output_groups": attr.string_list(doc = "Output groups to scan instead of the default files."),
        "targets": attr.label_list(mandatory = True, doc = "Targets whose outputs must not name the build directory."),
        "_check": attr.label(
            default = "//tools/testing:no_build_paths_check",
            executable = True,
            cfg = no_coverage_transition,
            doc = "Scans the outputs.",
        ),
        "_windows_os": windows_os_attr(),
    },
)
