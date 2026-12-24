"""Coverlet coverage for .NET test forwarders."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyRuntimeInfo")
load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_forwarded_run_environment")

visibility(["//dotnet/private"])

DxDotnetCoverageInfo = provider(
    doc = "Instrumented first-party .NET assemblies under one target.",
    fields = {
        "assemblies": "Depset of instrumented assembly files.",
        "pdbs": "Depset of their PDB files.",
    },
)

def _deps(ctx):
    out = list(getattr(ctx.rule.attr, "deps", None) or [])
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream != None:
        out.extend(upstream if type(upstream) == "list" else [upstream])
    return out

def _dx_dotnet_coverage_aspect_impl(target, ctx):
    if not ctx.configuration.coverage_enabled:
        return []
    deps = [dep for dep in _deps(ctx) if type(dep) == "Target" and DxDotnetCoverageInfo in dep]
    assemblies = []
    pdbs = []
    if DotnetAssemblyRuntimeInfo in target and ctx.coverage_instrumented():
        info = target[DotnetAssemblyRuntimeInfo]
        if info.pdbs:
            assemblies = info.libs
            pdbs = info.pdbs
    return [DxDotnetCoverageInfo(
        assemblies = depset(assemblies, transitive = [dep[DxDotnetCoverageInfo].assemblies for dep in deps]),
        pdbs = depset(pdbs, transitive = [dep[DxDotnetCoverageInfo].pdbs for dep in deps]),
    )]

dx_dotnet_coverage_aspect = aspect(
    implementation = _dx_dotnet_coverage_aspect_impl,
    doc = "Collects instrumented first-party .NET assemblies.",
    attr_aspects = ["deps", "upstream"],
)

def dx_dotnet_coverage_attrs():
    """Returns the attributes coverlet coverage needs besides dx_dotnet_coverage_tools()."""
    return {
        "_dx_coverlet": attr.label(
            default = Label("//dotnet/private/coverage:coverlet"),
            executable = True,
            cfg = "target",
        ),
    }

def dx_dotnet_coverage_tools():
    """Returns the coverage tools coverlet coverage needs."""
    return {"dx_coverlet_launcher": coverage_tool(Label("@dx_prebuilt//:runtime"), cfg = no_coverage_transition)}

def dx_dotnet_test_coverage(ctx, upstream):
    """Returns coverage providers that run the upstream .NET test under coverlet."""
    test_dlls = upstream[DotnetAssemblyRuntimeInfo].libs
    if not test_dlls:
        fail(str(ctx.label) + ": upstream test has no assembly")
    test_dll = test_dlls[0]
    assemblies = []
    pdbs = []
    if DxDotnetCoverageInfo in upstream:
        assemblies = upstream[DxDotnetCoverageInfo].assemblies.to_list()
        pdbs = upstream[DxDotnetCoverageInfo].pdbs.to_list()
    if not ctx.coverage_instrumented():
        assemblies = [a for a in assemblies if a != test_dll]
    upstream_exe = upstream[DefaultInfo].files_to_run.executable
    coverlet = ctx.attr._dx_coverlet[DefaultInfo]
    launcher = ctx.attr.dx_coverlet_launcher[0][DefaultInfo]
    lines = [
        "workspace\t" + ctx.workspace_name,
        "upstream\t" + rlocation_path(ctx, upstream_exe),
        "coverlet\t" + rlocation_path(ctx, coverlet.files_to_run.executable),
        "test_assembly\t" + rlocation_path(ctx, test_dll),
    ] + ["instrument\t" + rlocation_path(ctx, a) for a in assemblies]
    config = ctx.actions.declare_file(ctx.label.name + ".coverlet.cfg")
    ctx.actions.write(config, "\n".join(lines) + "\n")

    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = ["upstream"],
    )
    env = {}
    env["DX_COVERLET_CONFIG"] = rlocation_path(ctx, config)
    env["DX_RUNTIME_TOOL"] = "coverlet"
    runfiles = ctx.runfiles(
        files = [config, upstream_exe, coverlet.files_to_run.executable] + assemblies + pdbs,
        transitive_files = instrumented.instrumented_files,
    ).merge_all([coverlet.default_runfiles, launcher.default_runfiles])
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = runfiles,
        executable = ctx.executable.dx_coverlet_launcher,
    )
