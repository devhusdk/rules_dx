"""LCOV coverage for Haskell test forwarders, converted from hpc."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_forwarded_run_environment")
load("//haskell/private/toolchain:transition.bzl", "ghc_mingw_transition")

visibility(["//haskell/private"])

def dx_haskell_coverage_attrs():
    """Returns the attributes Haskell coverage needs besides dx_haskell_coverage_tools()."""
    return NATIVE_LAUNCHER_ATTRS

def dx_haskell_coverage_tools():
    """Returns the coverage tools Haskell coverage needs."""
    return {
        "dx_hpc_coverage": coverage_tool(Label("@dx_prebuilt//:runtime"), cfg = no_coverage_transition),
        "dx_hpc_lcov": coverage_tool(Label("@dx_prebuilt//:hpc_lcov"), cfg = ghc_mingw_transition),
    }

def dx_haskell_test_coverage(ctx, upstream):
    """Returns coverage providers that convert the upstream test's hpc data to LCOV."""
    binaries = [f for f in upstream[DefaultInfo].files.to_list() if f != upstream[DefaultInfo].files_to_run.executable]
    upstream_exe = binaries[0] if binaries else upstream[DefaultInfo].files_to_run.executable
    mix = [f for f in upstream[DefaultInfo].default_runfiles.files.to_list() if f.extension == "mix"]
    lcov = ctx.attr.dx_hpc_lcov[0][DefaultInfo]
    runner = ctx.attr.dx_hpc_coverage[0][DefaultInfo]
    descriptor = "program={}\nenv=DX_RUNTIME_TOOL\thpc_coverage\npath={}\npath={}\n".format(
        rlocation_path(ctx, runner.files_to_run.executable),
        rlocation_path(ctx, upstream_exe),
        rlocation_path(ctx, lcov.files_to_run.executable),
    )
    descriptor += "".join(["path={}\n".format(rlocation_path(ctx, f)) for f in mix])
    descriptor += "arg=--\n"
    launcher, _, launcher_runfiles = write_native_launcher(
        ctx,
        descriptor,
        launcher_name = ctx.label.name + "_coverage/" + ctx.label.name + "_upstream",
    )
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = ["upstream"],
    )
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream),
        runfiles = ctx.runfiles(files = [upstream_exe, runner.files_to_run.executable] + mix).merge_all([upstream[DefaultInfo].default_runfiles, lcov.default_runfiles, runner.default_runfiles, launcher_runfiles]),
        executable = launcher,
    )
