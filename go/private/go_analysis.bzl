"""Runs the errcheck, gotype, govet and staticcheck drivers over one rules_go package and records their reports."""

load("@rules_go//go:def.bzl", "GoArchive", "GoInfo")
load("@rules_go//go/private:providers.bzl", "GoStdLib")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core/quality:policy.bzl", "QualityPolicyInfo")
load("//core/quality:quality_tool.bzl", "quality_tool_executable")
load("//core/quality:sources.bzl", "language_helper_admits", "single_target")
load("//core/quality/private:native_config_impl.bzl", "DxNativeConfigInfo", "bound_config_targets", "collect_native_configs", "policy_config_targets")

visibility(["//core/quality", "//go/private/quality"])

GO_TOOLCHAIN_TYPE = "@rules_go//go:toolchain"

_DRIVERS = {
    "errcheck": "_errcheck",
    "gotype": "_gotype",
    "govet": "_govet",
    "staticcheck": "_staticcheck",
}

_CONFIG_ARGS = {
    "errcheck": lambda path: ["-exclude=" + path],
    "govet": lambda path: ["-config=" + path],
    "staticcheck": lambda path: ["-config", path],
}

_MNEMONICS = {
    "errcheck": "GoErrcheck",
    "gotype": "GoTypeCheck",
    "govet": "GoVet",
    "staticcheck": "GoStaticcheck",
}

GoAnalysisInfo = provider(
    doc = "Reports of the dx Go analysis drivers for one rules_go package.",
    fields = {
        "reports": "dict: registry tool id to the File holding that driver's JSON report.",
    },
)

def go_lang_version(sdk_version):
    """Returns the go<major>.<minor> language version for one Go SDK version, or None when it has none."""
    parts = sdk_version.removeprefix("go").split(".")
    minor = ""
    if len(parts) >= 2:
        for c in parts[1].elems():
            if not c.isdigit():
                break
            minor += c
    if len(parts) < 2 or not parts[0].isdigit() or minor == "":
        return None
    return "go" + parts[0] + "." + minor

def _analysis_lang(toolchain, label):
    version = go_lang_version(toolchain.sdk.version)
    if version == None:
        fail(str(label) + ": the Go analysis aspect cannot derive GoVersion from Go SDK version '" + toolchain.sdk.version + "'; register a Go SDK whose version starts with <major>.<minor>")
    return version

def _install_suffix(mode):
    suffix = mode.goos + "_" + mode.goarch
    if mode.race:
        suffix += "_race"
    elif mode.msan:
        suffix += "_msan"
    return suffix

def _go_files(files):
    return [f for f in files if f.extension == "go"]

def _package_sources(target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind.endswith("go_test"):
        files = list(ctx.rule.files.srcs)
        for embed in getattr(attrs, "embed", []):
            if GoInfo in embed:
                files += list(embed[GoInfo].srcs)
        return (_go_files(files), _importpath(attrs, ctx))
    source = target[GoArchive].source
    return (_go_files(source.srcs), source.importpath)

def _importpath(attrs, ctx):
    for embed in getattr(attrs, "embed", []):
        if GoInfo in embed and embed[GoInfo].importpath:
            return embed[GoInfo].importpath
    declared = getattr(attrs, "importpath", "")
    if declared:
        return declared
    return "test/" + ctx.label.package + "/" + ctx.label.name

def _bound_configs(target, ctx):
    """Returns the native configs bound to the target, keyed by driver."""
    flags = [ctx.attr._errcheck_config, ctx.attr._govet_config, ctx.attr._staticcheck_config]
    targets = bound_config_targets(ctx.rule.attr, policy_config_targets(ctx.attr._policy[QualityPolicyInfo], flags), str(target.label))
    return collect_native_configs([], sorted(_CONFIG_ARGS), str(target.label), {name: t[DxNativeConfigInfo] for name, t in targets.items()})

def _tool_arguments(info, tool):
    """Returns the driver arguments and extra inputs for one tool and its bound config."""
    if info == None:
        return [], depset()
    return (_CONFIG_ARGS[tool](info.config.path), info.closure)

def _go_analysis_impl(target, ctx):
    attrs = ctx.rule.attr
    if hasattr(attrs, "upstream"):
        upstream = single_target(attrs.upstream)
        if upstream == None or GoAnalysisInfo not in upstream:
            return []
        info = upstream[GoAnalysisInfo]
        return [info, OutputGroupInfo(**{"dx_" + tool: depset([report]) for tool, report in info.reports.items()})]
    if GoArchive not in target or not hasattr(ctx.rule.files, "srcs"):
        return []
    archive = target[GoArchive]
    (sources, importpath) = _package_sources(target, ctx)
    if not sources or not importpath:
        return []
    mode = archive.source.mode
    own_label = archive.data.label
    is_test = ctx.rule.kind.endswith("go_test")
    package_file = {}
    import_map = {}
    exports = []
    own = []
    for dep in archive.direct:
        if is_test and dep.data.label == own_label:
            own.append(dep.data)
            continue

        data = dep.data
        if not data.importmap or data.export_file == None:
            continue
        package_file[data.importmap] = data.export_file.path
        exports.append(data.export_file)
        if data.importpath and data.importpath != data.importmap:
            import_map[data.importpath] = data.importmap
    for data in own:
        if not data.importmap or data.export_file == None or data.importpath == importpath + "_test":
            continue
        package_file[data.importmap] = data.export_file.path
        exports.append(data.export_file)
        if data.importpath and data.importpath != data.importmap:
            import_map[data.importpath] = data.importmap
    stdlib = ctx.rule.attr._go_context_data[GoStdLib]
    toolchain = ctx.toolchains[GO_TOOLCHAIN_TYPE]
    cgo_dirs = [data.cgo_out_dir for data in own if data.importpath == importpath] if is_test else [archive.data.cgo_out_dir]
    cgo_go_srcs = None if mode.pure or not cgo_dirs else cgo_dirs[0]
    config = {
        "Cgo": not mode.pure,
        "CgoGoSrcs": cgo_go_srcs.path if cgo_go_srcs else "",
        "GOARCH": mode.goarch,
        "GOOS": mode.goos,
        "GoFiles": [f.path for f in sources],
        "GoVersion": _analysis_lang(toolchain, target.label) if toolchain != None else "",
        "ImportMap": import_map,
        "ImportPath": importpath,
        "OwnedFiles": [f.path for f in _go_files(ctx.rule.files.srcs) if f.is_source],
        "PackageFile": package_file,
        "StdlibDir": stdlib.root_file.path + "/" + _install_suffix(mode),
        "Tags": list(mode.tags),
    }
    config_file = ctx.actions.declare_file("dx_go_analysis/%s.config.json" % target.label.name)
    ctx.actions.write(config_file, json.encode(config))
    configs = _bound_configs(target, ctx)
    reports = {}
    for tool in sorted(_DRIVERS):
        report = ctx.actions.declare_file("dx_go_analysis/%s/%s.json" % (tool, target.label.name))
        (extra_args, extra_inputs) = _tool_arguments(configs.get(tool), tool)
        ctx.actions.run(
            mnemonic = _MNEMONICS[tool],
            progress_message = tool + " %{label}",
            executable = quality_tool_executable(getattr(ctx.attr, _DRIVERS[tool]), tool),
            arguments = ["-out", report.path, config_file.path] + extra_args,
            inputs = depset(sources + [config_file] + ([cgo_go_srcs] if cgo_go_srcs else []), transitive = [depset(exports), stdlib.libs, extra_inputs]),
            outputs = [report],
            resource_set = dx_heavy_resources,
            toolchain = None,
        )
        reports[tool] = report
    return [GoAnalysisInfo(reports = reports), OutputGroupInfo(**{"dx_" + tool: depset([report]) for tool, report in reports.items()})]

go_analysis_aspect = aspect(
    implementation = _go_analysis_impl,
    doc = "Runs the dx Go analysis drivers once per rules_go package against the compiled export data of its direct dependencies.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("go"),
    attrs = {
        "_policy": attr.label(
            default = "//config:workspace",
            providers = [QualityPolicyInfo],
        ),
        "_errcheck": attr.label(default = "//config:tool_errcheck"),
        "_errcheck_config": attr.label(default = "//config:config_errcheck"),
        "_gotype": attr.label(default = "//config:tool_gotype"),
        "_govet": attr.label(default = "//config:tool_govet"),
        "_govet_config": attr.label(default = "//config:config_govet"),
        "_staticcheck": attr.label(default = "//config:tool_staticcheck"),
        "_staticcheck_config": attr.label(default = "//config:config_staticcheck"),
    },
    toolchains = [config_common.toolchain_type(GO_TOOLCHAIN_TYPE, mandatory = False)],
)
