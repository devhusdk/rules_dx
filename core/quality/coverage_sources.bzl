"""Coverage source manifests from the instrumented files of top-level targets."""

load("//core:platform_key.bzl", "target_has")
load("//core/modules:platforms.bzl", "CPU_CONSTRAINTS", "HOST_PLATFORMS", "OS_CONSTRAINTS", "PLATFORMS")

visibility("public")

DX_COVERAGE_SOURCES_OUTPUT_GROUP = "dx_coverage_sources"

DX_BUILT_OUTPUT_GROUP = "dx_built"

DxCoverageSourcesInfo = provider(
    doc = "The inputs of one coverage source manifest.",
    fields = {
        "cell": "The target platform as `<os>_<cpu>`, or unknown.",
        "data": "Depset of instrumented files of the targets in data, which run inside the test and report into its coverage.",
        "files": "Depset of instrumented files.",
        "prod": "Depset of files that production dependencies own.",
    },
)

DxLibraryCoverageInfo = provider(
    doc = "The production sources of one library, for a test rule that names its libraries in `tested`. A test-only library has none.",
    fields = {"files": "Depset of the instrumented files the library itself owns, without those of its dependencies."},
)

def library_coverage_info(ctx, extensions):
    """Returns the DxLibraryCoverageInfo of a library rule for its srcs with one of the extensions, or no provider for a test-only library."""
    if ctx.attr.testonly:
        return []
    own = coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"], extensions = [extension.removeprefix(".") for extension in extensions])
    return [DxLibraryCoverageInfo(files = own.instrumented_files)]

_OS = {PLATFORMS[name]["os"]: True for name in HOST_PLATFORMS}
_CPU = {PLATFORMS[name]["cpu"]: True for name in HOST_PLATFORMS}
_EDGE_ATTRS = ["deps", "associates", "embed", "main", "upstream", "crate", "coverage_lib", "program", "ts_project", "venv"]

def _cell(ctx):
    """Returns the target platform as `<os>_<cpu>`, or unknown."""
    os = [name for name in _OS if target_has(ctx, getattr(ctx.attr, "_os_" + name))]
    cpu = [name for name in _CPU if target_has(ctx, getattr(ctx.attr, "_cpu_" + name))]
    if len(os) == 1 and len(cpu) == 1:
        return os[0] + "_" + cpu[0]
    return "unknown"

def _row(kind, file):
    """Returns the manifest row for one main-repo file, or None for other repos."""
    if file.short_path.startswith("../"):
        return None
    return "%s %s %s" % (kind, "source" if file.is_source else "generated", file.short_path)

def _prod_row(file):
    """Returns the prod row for a file a production dependency owns."""
    return _row("prod", file)

def _file_row(file):
    """Returns the test row for an instrumented file; a prod row for the same file wins."""
    return _row("test", file)

def _edges(ctx):
    """Returns the targets behind the rule's dependency and wrapper edges."""
    edges = []
    for name in _EDGE_ATTRS:
        value = getattr(ctx.rule.attr, name, None)
        if type(value) == "Target":
            edges.append(value)
        elif type(value) == "list":
            edges += [dep for dep in value if type(dep) == "Target"]
    return edges

def _data_files(ctx):
    """Returns the instrumented files of each target in the rule's data."""
    data = getattr(ctx.rule.attr, "data", None)
    if type(data) != "list":
        return []
    return [
        dep[InstrumentedFilesInfo].instrumented_files
        for dep in data
        if type(dep) == "Target" and InstrumentedFilesInfo in dep
    ]

def _tested_files(ctx):
    """Returns the production sources of each library in the rule's tested."""
    return [
        dep[DxLibraryCoverageInfo].files
        for dep in getattr(ctx.rule.attr, "tested", None) or []
        if DxLibraryCoverageInfo in dep
    ]

def _built(target):
    """Returns the files that building the target alone would build: its default outputs, and what an executable needs to run."""
    info = target[DefaultInfo]
    runfiles = info.default_runfiles if info.files_to_run and info.files_to_run.executable else None
    return depset(transitive = [info.files] + ([runfiles.files] if runfiles else []))

def _dx_coverage_sources_aspect_impl(target, ctx):
    """Writes the target's instrumented main-repo sources as one manifest and groups what the target builds."""
    if AnalysisTestResultInfo in target:
        return []
    test = ctx.rule.kind.endswith("_test") or getattr(ctx.rule.attr, "testonly", False)
    files = target[InstrumentedFilesInfo].instrumented_files if InstrumentedFilesInfo in target else depset()
    deps = [dep[DxCoverageSourcesInfo] for dep in _edges(ctx) if DxCoverageSourcesInfo in dep]
    data = depset(transitive = _data_files(ctx) + [dep.data for dep in deps])
    prod = depset(transitive = [dep.prod for dep in deps] + _tested_files(ctx) + ([] if test else [files]))
    if test:
        files = depset(transitive = [files, data])
    groups = {DX_BUILT_OUTPUT_GROUP: _built(target)}
    if not files:
        infos = [DxCoverageSourcesInfo(cell = "unknown", data = data, files = files, prod = prod)] if deps or data else []
        return infos + [OutputGroupInfo(**groups)]
    cell = _cell(ctx)
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    args.add("v2 cell " + cell)
    args.add_all(prod, map_each = _prod_row)
    args.add_all(files, map_each = _file_row)
    manifest = ctx.actions.declare_file(ctx.label.name + ".dx_coverage_sources.txt")
    ctx.actions.write(manifest, args)
    return [
        DxCoverageSourcesInfo(cell = cell, data = data, files = files, prod = prod),
        OutputGroupInfo(**(groups | {DX_COVERAGE_SOURCES_OUTPUT_GROUP: depset([manifest])})),
    ]

dx_coverage_sources_aspect = aspect(
    implementation = _dx_coverage_sources_aspect_impl,
    doc = "Writes the instrumented main-repo sources of a top-level target, and groups its outputs for a build that asks for output groups instead of default outputs.",
    attr_aspects = _EDGE_ATTRS,
    attrs = {
        "_cpu_" + name: attr.label(default = CPU_CONSTRAINTS[name])
        for name in _CPU
    } | {
        "_os_" + name: attr.label(default = OS_CONSTRAINTS[name][0])
        for name in _OS
    },
)
