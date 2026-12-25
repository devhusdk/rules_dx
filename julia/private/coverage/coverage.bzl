"""Coverage.jl-style LCOV for Julia test forwarders."""

load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_forwarded_run_environment")

visibility(["//julia/private"])

DxJuliaCoverageInfo = provider(
    doc = "The srcs of one Julia target and of the targets in its deps.",
    fields = {"files": "Depset of source files."},
)

def _dx_julia_coverage_aspect_impl(_target, ctx):
    if not ctx.configuration.coverage_enabled:
        return []
    deps = list(getattr(ctx.rule.attr, "deps", None) or [])
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream != None:
        deps.append(upstream)
    return [DxJuliaCoverageInfo(files = depset(
        getattr(ctx.rule.files, "srcs", []),
        transitive = [dep[DxJuliaCoverageInfo].files for dep in deps if DxJuliaCoverageInfo in dep],
    ))]

dx_julia_coverage_aspect = aspect(
    implementation = _dx_julia_coverage_aspect_impl,
    doc = "Collects the Julia sources a test depends on through srcs and deps.",
    attr_aspects = ["deps", "upstream"],
)

def dx_julia_coverage_attrs():
    """Returns the attributes the Julia coverage runner needs."""
    return {
        "_dx_julia_coverage_runner": attr.label(
            default = Label("//julia/private/coverage:runner"),
            executable = True,
            cfg = config.exec(exec_group = "test"),
        ),
    }

def dx_julia_test_coverage(ctx, upstream):
    """Returns coverage providers that run the upstream Julia test and write LCOV."""
    upstream_exe = upstream[DefaultInfo].files_to_run.executable
    runner = ctx.attr._dx_julia_coverage_runner[DefaultInfo]
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = ["upstream"],
    )
    loadable = {f: True for f in depset(transitive = [
        upstream[DefaultInfo].default_runfiles.files,
        upstream[DxJuliaCoverageInfo].files,
    ]).to_list()}
    repo = ctx.label.repo_name or ctx.workspace_name
    paths = {}
    for f in instrumented.instrumented_files.to_list():
        if f.extension != "jl" or f not in loadable:
            continue
        sp = f.short_path
        if sp.startswith("../"):
            owner, _, rest = sp[3:].partition("/")
            if owner == repo:
                paths[rest] = True
        elif repo == ctx.workspace_name:
            paths[sp] = True
    paths = sorted(paths.keys())
    config = ctx.actions.declare_file(ctx.label.name + ".julia_coverage.cfg")
    ctx.actions.write(config, "\n".join(
        ["workspace\t" + repo, "upstream\t" + rlocation_path(ctx, upstream_exe)] +
        ["source\t" + p for p in paths],
    ) + "\n")
    env = {}
    env["DX_JULIA_COVERAGE_CONFIG"] = rlocation_path(ctx, config)
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = ctx.runfiles(files = [config, upstream_exe]).merge(runner.default_runfiles),
        executable = ctx.executable._dx_julia_coverage_runner,
    )
