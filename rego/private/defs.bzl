"""Rego source ownership for dx quality."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":providers.bzl", "RegoInfo")

def _rego_library_impl(ctx):
    transitive_srcs = depset(
        ctx.files.srcs,
        transitive = [dep[RegoInfo].transitive_srcs for dep in ctx.attr.deps],
    )
    transitive_data = depset(
        ctx.files.data,
        transitive = [dep[RegoInfo].transitive_data for dep in ctx.attr.deps],
    )
    return [
        DefaultInfo(files = depset(transitive = [transitive_srcs, transitive_data])),
        RegoInfo(transitive_srcs = transitive_srcs, transitive_data = transitive_data),
        dx_quality_sources(ctx.files.srcs, [("rego", ["rego"])], str(ctx.label)),
    ]

rego_library = rule(
    implementation = _rego_library_impl,
    doc = "Owns the Rego files of one package for dx quality.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".rego"], doc = "Rego files of this package."),
        "data": attr.label_list(allow_files = [".json", ".yaml", ".yml"], doc = "Data files loaded with the Rego files; not checked by dx quality."),
        "deps": attr.label_list(providers = [RegoInfo], doc = "Rego libraries this package depends on."),
    },
)

def _staged_dest(f):
    """Returns the repository-relative path a file is staged at."""
    path = f.short_path
    if path.startswith("../"):
        parts = path[3:].split("/", 1)
        if len(parts) != 2:
            fail("rego_test: cannot stage " + path)
        path = parts[1]
    if "\t" in path or "\n" in path:
        fail("rego_test: unsupported characters in " + path)
    return path

def _rego_test_impl(ctx):
    if len(ctx.files.srcs) == 0:
        fail("rego_test: srcs must be non-empty")
    transitive_srcs = depset(
        ctx.files.srcs,
        transitive = [dep[RegoInfo].transitive_srcs for dep in ctx.attr.deps],
    )
    transitive_data = depset(
        ctx.files.data,
        transitive = [dep[RegoInfo].transitive_data for dep in ctx.attr.deps],
    )
    staged = {}
    for f in sorted(depset(transitive = [transitive_srcs, transitive_data]).to_list(), key = lambda f: f.short_path):
        dest = _staged_dest(f)
        if dest in staged and staged[dest] != f:
            fail("rego_test: {} and {} both stage as {}".format(staged[dest].path, f.path, dest))
        staged[dest] = f
    opa = ctx.file._opa
    lines = ["opa=" + rlocation_path(ctx, opa)]
    for dest in sorted(staged.keys()):
        lines.append("file=" + rlocation_path(ctx, staged[dest]) + "\t" + dest)
    manifest = ctx.actions.declare_file(ctx.label.name + "_rego_test.manifest")
    ctx.actions.write(manifest, "\n".join(lines) + "\n")
    if ctx.target_platform_has_constraint(ctx.attr._windows_os[platform_common.ConstraintValueInfo]):
        executable = ctx.actions.declare_file(ctx.label.name + ".exe")
    else:
        executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = executable, target_file = ctx.executable._launcher, is_executable = True)
    runfiles = ctx.runfiles(files = staged.values() + [manifest, opa])
    runfiles = runfiles.merge(ctx.attr._launcher[0][DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo({"DX_REGO_TEST_MANIFEST": rlocation_path(ctx, manifest), "DX_RUNTIME_TOOL": "opa_test"}),
        OutputGroupInfo(rego_test_manifest = depset([manifest])),
        RegoInfo(transitive_srcs = transitive_srcs, transitive_data = transitive_data),
        dx_quality_sources(ctx.files.srcs, [("rego", ["rego"])], str(ctx.label)),
    ]

_REGO_TEST_ATTRS = {
    "srcs": attr.label_list(allow_files = [".rego"], mandatory = True, doc = "Rego test files."),
    "data": attr.label_list(allow_files = [".json", ".yaml", ".yml"], doc = "Data files loaded with the Rego files."),
    "deps": attr.label_list(providers = [RegoInfo], doc = "Rego libraries the tests import."),
    "_opa": attr.label(default = Label(TOOL_DEFAULTS["tool_opa"]), allow_single_file = True, cfg = "target"),
    "_launcher": attr.label(default = Label("@dx_prebuilt//:runtime"), executable = True, cfg = no_coverage_transition),
    "_windows_os": attr.label(default = "@platforms//os:windows"),
}

_rego_test = rule(
    implementation = _rego_test_impl,
    doc = "Runs opa test over Rego files and their library dependencies.",
    test = True,
    attrs = _REGO_TEST_ATTRS,
)

rego_exec = rule(
    implementation = _rego_test_impl,
    doc = "Builds the opa test launcher as a plain executable.",
    executable = True,
    attrs = _REGO_TEST_ATTRS,
)

def rego_test(name, *, srcs, visibility = None, **kwargs):
    """Runs opa test over Rego files and their library dependencies."""
    kwargs.setdefault("size", "small")
    _rego_test(name = name, srcs = srcs, visibility = visibility, **kwargs)
