"""Rego source ownership for dx quality."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core:fuzz_bench.bzl", "merge_tags")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_lcov_merger_attr", "dx_quality_sources", "dx_test_resource_kwargs", "dx_test_resources_attr", "dx_test_resources_execution_info")
load("//rego/private/quality:checks.bzl", "REGO_CHECKS", "REGO_SOURCE_SPECS")
load(":library.bzl", _rego_library = "rego_library")
load(":providers.bzl", "RegoInfo")
load(":version.bzl", "REGO_VERSION_ATTR", "rego_version_of")

visibility(["//rego", "//rego/tests"])

def rego_library(name, **kwargs):
    """Owns the Rego files of one package for dx quality."""
    dx_declare_checked(_rego_library, name = name, checks = REGO_CHECKS, **kwargs)

def _staged_dest(f, label):
    """Returns the repository-relative path a file is staged at."""
    path = f.short_path
    if path.startswith("../"):
        parts = path[3:].split("/", 1)
        if len(parts) != 2:
            fail("{}: cannot stage {}".format(label, path))
        path = parts[1]
    if "\t" in path or "\n" in path:
        fail("{}: unsupported characters in {}".format(label, path))
    return path

def _rego_test_impl(ctx):
    if len(ctx.files.srcs) == 0:
        fail("{}: needs srcs.".format(ctx.label))
    rego_version = rego_version_of(ctx, RegoInfo)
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
        dest = _staged_dest(f, ctx.label)
        if dest in staged and staged[dest] != f:
            fail("{}: {} and {} both stage as {}".format(ctx.label, staged[dest].path, f.path, dest))
        staged[dest] = f
    opa = ctx.file._opa
    lines = ["opa=" + rlocation_path(ctx, opa)]
    if rego_version == 0:
        lines.append("v0_compatible")
    if ctx.attr.bench:
        lines.append("bench")
    for dest in sorted(staged.keys()):
        lines.append("file=" + rlocation_path(ctx, staged[dest]) + "\t" + dest)
    manifest = ctx.actions.declare_file(ctx.label.name + "_rego_test.manifest")
    ctx.actions.write(manifest, "\n".join(lines) + "\n")
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._launcher, is_executable = True)
    runfiles = ctx.runfiles(files = staged.values() + [manifest, opa])
    runfiles = runfiles.merge(ctx.attr._launcher[0][DefaultInfo].default_runfiles)
    env = {"DX_REGO_TEST_MANIFEST": rlocation_path(ctx, manifest), "DX_RUNTIME_TOOL": "opa_test"}
    if ctx.configuration.coverage_enabled:
        env["DX_REGO_TEST_COVERAGE"] = "1"
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo(env),
        OutputGroupInfo(rego_test_manifest = depset([manifest])),
        RegoInfo(rego_version = rego_version, transitive_srcs = transitive_srcs, transitive_data = transitive_data),
        dx_quality_sources(ctx.files.srcs, REGO_SOURCE_SPECS, str(ctx.label)),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = ["deps"], extensions = ["rego"]),
    ] + dx_test_resources_execution_info(ctx)

_REGO_TEST_ATTRS = {
    "srcs": attr.label_list(allow_files = [".rego"], mandatory = True, doc = "Rego test files."),
    "data": attr.label_list(allow_files = [".json", ".yaml", ".yml"], doc = "Data files loaded with the Rego files."),
    "deps": attr.label_list(providers = [RegoInfo], doc = "Rego libraries the tests import."),
    "rego_version": REGO_VERSION_ATTR,
    "bench": attr.bool(doc = "Under dx bench, times each test rule with opa test --bench and writes dx-bench.json."),
    "_opa": attr.label(default = Label(TOOL_DEFAULTS["tool_opa"]), allow_single_file = True, cfg = "target"),
    "_launcher": attr.label(default = Label("@dx_prebuilt//:runtime"), executable = True, cfg = no_coverage_transition),
    "_windows_os": windows_os_attr(),
} | dx_lcov_merger_attr() | dx_test_resources_attr()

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
    dx_declare_checked(_rego_test, name = name, checks = REGO_CHECKS, srcs = srcs, visibility = visibility, **dx_test_resource_kwargs(kwargs))

def rego_bench(name, *, srcs, tags = None, **kwargs):
    """A rego_test run by dx bench, which times each test_ rule with opa test --bench and writes dx-bench.json."""
    rego_test(name, srcs = srcs, bench = True, tags = merge_tags(tags, "dx-bench"), **kwargs)
