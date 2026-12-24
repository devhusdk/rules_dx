"""Runs a sancov-instrumented native test and writes its LCOV report for Bazel coverage."""

load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "macos_os_attr", "target_is_macos", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_forwarded_run_environment")

visibility(["//zig/private"])

def dx_sancov_attrs():
    """Returns the attributes sancov coverage needs besides dx_sancov_tools()."""
    return {
        "_macos": macos_os_attr(),
        "_windows_os": windows_os_attr(),
    }

def dx_sancov_tools():
    """Returns the coverage tools sancov coverage needs."""
    return {
        "dx_sancov_launcher": coverage_tool(Label("//tools/coverage/sancov:launcher_or_none"), cfg = no_coverage_transition, executable = False),
        "dx_sancov_symbolizer": coverage_tool(Label("@llvm//tools:llvm-symbolizer"), allow_files = True),
    }

def dx_sancov_test_coverage(ctx, upstream, sources, dependency_attributes = ["upstream"]):
    """Returns coverage providers that read the sancov PCs the upstream test writes, on macOS and Windows only."""
    macos = target_is_macos(ctx)
    if not macos and not target_is_windows(ctx):
        return None
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = dependency_attributes,
    )
    sources = [f for f in sources if f.is_source and not f.short_path.startswith("../")]
    manifest = ctx.actions.declare_file(ctx.label.name + ".sancov_sources")
    ctx.actions.write(manifest, "".join([f.short_path + "\n" for f in sources]))
    exe = upstream[DefaultInfo].files_to_run.executable
    symbolizer = ctx.executable.dx_sancov_symbolizer
    dsyms = upstream[OutputGroupInfo].dsyms.to_list() if macos else []
    launcher = ctx.attr.dx_sancov_launcher[0][DefaultInfo]
    env = {
        "DX_LLVM_SYMBOLIZER": rlocation_path(ctx, symbolizer),
        "DX_SANCOV_SOURCES": rlocation_path(ctx, manifest),
        "DX_RUNTIME_TOOL": "sancov",
        "DX_SANCOV_UPSTREAM": rlocation_path(ctx, exe),
    } | {"DX_SANCOV_DSYM": rlocation_path(ctx, dsym) for dsym in dsyms}
    runfiles = ctx.runfiles(files = [manifest, exe, symbolizer] + dsyms + sources).merge_all([
        upstream[DefaultInfo].default_runfiles,
        launcher.default_runfiles,
    ])
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = runfiles,
        executable = launcher.files_to_run.executable,
    )
