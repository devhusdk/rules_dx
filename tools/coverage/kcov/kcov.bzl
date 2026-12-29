"""Runs a native test under kcov and writes its LCOV report for Bazel coverage."""

load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings", "no_coverage_transition")
load("//core:platform_key.bzl", "target_is_os")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_forwarded_run_environment")

visibility(["//fortran/private", "//zig/private"])

_STRIP = "//command_line_option:strip"

KCOV_UPSTREAM_SETTINGS = [_STRIP] + COVERAGE_SETTINGS

def kcov_upstream_settings(settings, kcov_flag):
    """Returns the values that build a test upstream uninstrumented, and under coverage unstripped with kcov_flag on."""
    coverage = settings["//command_line_option:collect_code_coverage"]
    return coverage_settings(settings) | {
        _STRIP: "never" if coverage else settings[_STRIP],
        kcov_flag: coverage,
    }

def dx_kcov_attrs():
    """Returns the attributes kcov coverage needs besides dx_kcov_tools()."""
    return {
        "_dx_kcov_linux": attr.label(
            default = Label("@platforms//os:linux"),
        ),
    }

def dx_kcov_tools():
    """Returns the coverage tools kcov coverage needs."""
    return {
        "dx_kcov": coverage_tool(Label("//tools/coverage/kcov:kcov_or_none"), executable = False),
        "dx_kcov_launcher": coverage_tool(Label("//tools/coverage/kcov:kcov_launcher")),
        "dx_to_lcov": coverage_tool(Label("//tools/coverage/kcov:to_lcov_or_none"), cfg = no_coverage_transition, executable = False),
    }

def dx_kcov_test_coverage(ctx, upstream, sources, dependency_attributes = ["upstream"]):
    """Returns coverage providers that run the upstream test under kcov over sources."""
    if not target_is_os(ctx, "_dx_kcov_linux"):
        return None
    kcov = ctx.attr.dx_kcov[DefaultInfo].files_to_run.executable
    if kcov == None:
        return None
    sources = [f for f in sources if f.is_source and not f.short_path.startswith("../")]
    if not sources:
        return None
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = dependency_attributes,
    )
    manifest = ctx.actions.declare_file(ctx.label.name + ".kcov_sources")
    ctx.actions.write(manifest, "".join([f.short_path + "\n" for f in sources]))
    exe = upstream[DefaultInfo].files_to_run.executable
    to_lcov = ctx.attr.dx_to_lcov[0][DefaultInfo]
    env = {
        "DX_KCOV": rlocation_path(ctx, kcov),
        "DX_KCOV_SOURCES": rlocation_path(ctx, manifest),
        "DX_KCOV_UPSTREAM": rlocation_path(ctx, exe),
        "DX_TO_LCOV": rlocation_path(ctx, to_lcov.files_to_run.executable),
    }
    runfiles = ctx.runfiles(files = [manifest, exe, kcov] + sources).merge_all([
        upstream[DefaultInfo].default_runfiles,
        ctx.attr.dx_kcov[DefaultInfo].default_runfiles,
        to_lcov.default_runfiles,
        ctx.attr.dx_kcov_launcher[DefaultInfo].default_runfiles,
    ])
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = runfiles,
        executable = ctx.executable.dx_kcov_launcher,
    )
