"""Compiles a C# target with the SDK analyzers and records the SARIF log."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_dotnet//dotnet/private:common.bzl", "resolve_enable_net_analyzers", "resolve_enforce_code_style_in_build")
load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo", "DotnetAssemblyRuntimeInfo", "DotnetBinaryInfo", "NuGetInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/quality:policy.bzl", "QualityPolicyInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "forwarded_upstream", "language_helper_admits")
load("//core/quality/private:native_config_impl.bzl", "bound_config_targets", "policy_config_targets")
load("//dotnet/private:benchmarkdotnet.bzl", "BENCHMARKDOTNET")
load(":tfm.bzl", "merged_tfm_info")

visibility("public")

_TEXT_EXTENSIONS = ["config", "ini", "json", "toml", "xml", "yaml", "yml"]

_TOOLCHAIN = "@rules_dotnet//dotnet/toolchain:toolchain_type"

RoslynInfo = provider(
    doc = "SARIF logs from compiling one C# target with the SDK analyzers, one per target framework.",
    fields = {
        "deps_maps": "list of File: direct dependencies with their reference assemblies per target framework.",
        "sarifs": "list of File: SARIF 2.1 log per target framework.",
        "statuses": "list of File: csc exit code per target framework.",
        "tfms": "list of string: target framework per entry, in ascending version order.",
    },
)

CSharpAnalyzerInfo = provider(
    doc = "Marks a C# target that is itself a compiler analyzer, which roslyn_aspect leaves out.",
    fields = {},
)

def is_csharp_compilation(attrs):
    """Reports whether the attributes are those of a C# rule that compiles."""
    return hasattr(attrs, "additionalfiles") and hasattr(attrs, "analyzer_configs") and hasattr(attrs, "_targeting_pack")

def _is_analyzer(attrs):
    return getattr(attrs, "is_analyzer", False) or getattr(attrs, "is_language_specific_analyzer", False)

def _analysis_level(csc, tfm):
    marker = "/sdk/"
    sdk_version = csc.path.partition(marker)[2].partition("/")[0]
    sdk_major = sdk_version.partition(".")[0]
    if tfm.startswith("net") and tfm.endswith(".0") and tfm[3:-2].isdigit() and int(tfm[3:-2]) >= 5:
        return tfm[3:-2]
    return sdk_major

def _bound_config(attrs, ctx, label):
    """Returns the roslyn config file and its closure from the hints, else from the policy."""
    configs = policy_config_targets(ctx.attr._policy[QualityPolicyInfo], [ctx.attr._roslyn_config])
    target = bound_config_targets(attrs, configs, str(label)).get("roslyn")
    if not target:
        fail("roslyn: %s has no roslyn config; bind a dx_tool_config(tool = \"roslyn\") or a policy with the dx base" % label)
    return target[DxNativeConfigInfo].config, target[DxNativeConfigInfo].closure

def _reference_paths(dep, transitive):
    """Returns the paths of every reference assembly that a dependency can bring into the compile."""
    files = dep.refs + dep.irefs + dep.exports
    if transitive:
        files = files + dep.transitive_refs.to_list()
    return {file.path: None for file in files}.keys()

def _is_code_only_package(dep):
    """Reports whether a NuGet package brings nothing but assemblies to compile against and load."""
    compiled = dep[DotnetAssemblyCompileInfo]
    runtime = dep[DotnetAssemblyRuntimeInfo]
    return not (runtime.native or runtime.data or compiled.analyzers or compiled.analyzers_csharp)

def _declared_label(dep):
    """Returns the label that a BUILD file names a dependency by."""
    label = dep.label
    name, _, version = label.package.partition("/")
    if NuGetInfo in dep and version and label.name == version:
        return "@@%s//%s:%s" % (label.repo_name, name, name)
    return str(label)

def _closure_line(file):
    """Returns the line of a file that can load a package by name, or None for any other file."""
    if file.extension in ["dll", "exe"] or file.extension in _TEXT_EXTENSIONS:
        return "file\t" + file.path
    return None

def _runtime_packages(ctx, declared_deps, sections, own_files, sarif, program, deps_map, launch):
    """Writes the deps map without the packages that the program may load at run time."""
    closure = ctx.actions.declare_file(deps_map.basename + ".closure", sibling = deps_map)
    lines = ctx.actions.args()
    lines.set_param_file_format("multiline")
    lines.add("target\t")
    lines.add_all(own_files, map_each = _closure_line)
    for kind, label, files in sections:
        lines.add("%s\t%s" % (kind, label))
        lines.add_all(files, map_each = _closure_line)
    ctx.actions.write(closure, lines)
    args = ctx.actions.args()
    args.add("--runtime_packages")
    args.add_all([declared_deps, closure, sarif, program, deps_map])
    args.set_param_file_format("multiline")
    args.use_param_file("@%s", use_always = True)
    ctx.actions.run(
        mnemonic = "CSharpRoslyn",
        progress_message = "Unused packages %{label}",
        arguments = launch.arguments + [args],
        inputs = depset(
            [declared_deps, closure, sarif, program] + own_files,
            transitive = [launch.inputs] + [files for _, _, files in sections],
        ),
        outputs = [deps_map],
        **launch.options,
    )

def _missing_analyzers(attrs, enabled, paths):
    """Returns the paths of the SDK analyzers that the target's own compile does not run."""
    return [path for path in paths if not enabled or path.rpartition("/")[2] in attrs.excluded_analyzers]

def _roslyn_impl(target, ctx):
    attrs = ctx.rule.attr
    if not is_csharp_compilation(attrs):
        if forwarded_upstream(attrs, CSharpAnalyzerInfo) != None:
            return [CSharpAnalyzerInfo()]
        merged = merged_tfm_info(attrs, RoslynInfo)
        return [merged] if merged != None else []
    if _is_analyzer(attrs):
        return [CSharpAnalyzerInfo()]

    toolchain = ctx.toolchains[_TOOLCHAIN]
    if toolchain == None:
        fail("roslyn: " + str(target.label) + " needs a resolved rules_dotnet toolchain")
    tfm = attrs._target_framework[BuildSettingInfo].value
    csc = toolchain.csharp_compiler.files_to_run.executable
    runtime = toolchain.runtime.files_to_run.executable
    worker_info = helper_target(ctx.attr._worker)[DotnetBinaryInfo]
    worker_dll = worker_info.dll

    compile_info = target[DotnetAssemblyCompileInfo]
    sdk_analyzers = csc.path.replace("/Roslyn/bincore/csc.dll", "/Sdks/Microsoft.NET.Sdk/analyzers")
    level = _analysis_level(csc, tfm)

    sarif = ctx.actions.declare_file("dx_roslyn/%s/%s.sarif" % (target.label.name, tfm))
    status = ctx.actions.declare_file("dx_roslyn/%s/%s.exit" % (target.label.name, tfm))
    deps_map = ctx.actions.declare_file("dx_roslyn/%s/%s.deps.json" % (target.label.name, tfm))
    declared = ctx.actions.declare_file("dx_roslyn/%s/%s/_ReferenceTrimmer_DeclaredReferences.tsv" % (target.label.name, tfm))

    program = ctx.actions.declare_file("dx_roslyn/%s/%s.out/%s.dll" % (target.label.name, tfm, compile_info.name))

    rows = []
    mapped = []
    sections = []
    has_package = False
    labels = [dep.label for dep in attrs.deps]
    injected = BENCHMARKDOTNET if BENCHMARKDOTNET[-1] in labels else []
    for dep in attrs.deps:
        if DotnetAssemblyCompileInfo not in dep or dep.label in injected:
            continue
        is_package = NuGetInfo in dep
        reported = not is_package or _is_code_only_package(dep)
        label = _declared_label(dep)
        sections.append(("package" if is_package and reported else "dep", label, dep[DefaultInfo].default_runfiles.files))
        if not reported:
            continue
        has_package = has_package or is_package
        paths = _reference_paths(dep[DotnetAssemblyCompileInfo], is_package or not toolchain.strict_deps[BuildSettingInfo].value)
        if not paths:
            continue
        mapped.append({"label": label, "refs": paths})
        rows += ["%s\tReference\t%s\t" % (path, label) for path in paths]
    ctx.actions.write(declared, "".join([row + "\n" for row in rows]))
    assembly_info = []
    if not attrs.version:
        assembly_info = [ctx.actions.declare_file("dx_roslyn/%s/%s/AssemblyInfo.g.cs" % (target.label.name, tfm))]
        ctx.actions.write(assembly_info[0], '[assembly: global::System.Reflection.AssemblyVersion("1.0.0.0")]\n')
    if "dx-keep" in attrs.tags:
        mapped = []
    has_package = has_package and mapped
    declared_deps = ctx.actions.declare_file(deps_map.basename + ".declared", sibling = deps_map) if has_package else deps_map
    ctx.actions.write(declared_deps, json.encode({"package": target.label.package, "target": target.label.name.removesuffix("_upstream"), "deps": mapped}))
    trimmer = [f for f in helper_target(ctx.attr._reference_trimmer).files.to_list() if f.basename == "ReferenceTrimmer.Analyzer.dll"]

    args = ctx.actions.args()
    args.add("--status", status)
    net_analyzers = attrs.run_analyzers and resolve_enable_net_analyzers(ctx.rule)
    code_style = attrs.run_analyzers and resolve_enforce_code_style_in_build(ctx.rule)
    codestyle = csc.path.replace("/Roslyn/bincore/csc.dll", "/Sdks/Microsoft.NET.Sdk/codestyle/cs")
    args.add_all(_missing_analyzers(attrs, net_analyzers, [
        sdk_analyzers + "/Microsoft.CodeAnalysis.NetAnalyzers.dll",
        sdk_analyzers + "/Microsoft.CodeAnalysis.CSharp.NetAnalyzers.dll",
    ]), format_each = "/analyzer:%s")
    args.add_all(_missing_analyzers(attrs, code_style, [
        codestyle + "/Microsoft.CodeAnalysis.CodeStyle.dll",
        codestyle + "/Microsoft.CodeAnalysis.CSharp.CodeStyle.dll",
    ]), format_each = "/analyzer:%s")
    if not net_analyzers:
        args.add(sdk_analyzers + "/build/config/analysislevel_" + level + "_default.globalconfig", format = "/analyzerconfig:%s")
    analyzer_configs = [] if attrs.run_analyzers else ctx.rule.files.analyzer_configs
    additionalfiles = [] if attrs.run_analyzers else ctx.rule.files.additionalfiles
    args.add_all(analyzer_configs, format_each = "/analyzerconfig:%s")
    args.add_all(additionalfiles, format_each = "/additionalfile:%s")
    args.add_all(trimmer, format_each = "/analyzer:%s")
    config, config_closure = _bound_config(attrs, ctx, target.label)
    args.add(config, format = "/analyzerconfig:%s")
    args.add(declared, format = "/additionalfile:%s")
    args.add("%s/%s.out/%s.xml" % (sarif.dirname, tfm, compile_info.name), format = "/doc:%s")
    args.add("/warnaserror-")
    args.add(program, format = "/out:%s")
    args.add(sarif, format = "/errorlog:%s,version=2.1")
    args.add_all(assembly_info)
    args.set_param_file_format("multiline")
    args.use_param_file("@%s", use_always = True)

    launch = struct(
        arguments = [worker_dll.path, csc.path],
        inputs = depset([runtime, csc], transitive = [
            toolchain.runtime.default_runfiles.files,
            toolchain.csharp_compiler.default_runfiles.files,
        ]),
        options = {
            "env": {"DOTNET_CLI_HOME": runtime.dirname},
            "executable": runtime,
            "execution_requirements": {
                "requires-worker-protocol": "json",
                "supports-workers": "1",
            },
            "toolchain": _TOOLCHAIN,
            "tools": [worker_dll, worker_info.runtimeconfig_json],
        },
    )
    ctx.actions.run(
        mnemonic = "CSharpRoslyn",
        progress_message = "Roslyn analyzers %{label}",
        arguments = launch.arguments + [compile_info.compile_args, args],
        inputs = depset(
            direct = [declared] + assembly_info + trimmer + analyzer_configs + additionalfiles,
            transitive = [launch.inputs, config_closure, compile_info.compile_inputs],
        ),
        outputs = [sarif, status, program],
        resource_set = dx_heavy_resources,
        **launch.options,
    )
    if has_package:
        own_files = [
            file
            for file in getattr(ctx.rule.files, "appsetting_files", []) + ctx.rule.files.content_files + ctx.rule.files.data
            if file.extension in _TEXT_EXTENSIONS
        ]
        _runtime_packages(ctx, declared_deps, sections, own_files, sarif, program, deps_map, launch)
    return [RoslynInfo(deps_maps = [deps_map], sarifs = [sarif], statuses = [status], tfms = [tfm])]

roslyn_aspect = aspect(
    implementation = _roslyn_impl,
    doc = "Compiles a C# target with the SDK analyzers and records the SARIF log.",
    attr_aspects = ["upstream", "dx_tfm_variants"],
    propagation_predicate = language_helper_admits("dotnet"),
    attrs = {
        "_worker": helper_attr("roslyn_worker"),
        "_reference_trimmer": helper_attr("reference_trimmer", cfg = "target"),
        "_policy": attr.label(
            default = "//config:workspace",
            providers = [QualityPolicyInfo],
        ),
        "_roslyn_config": attr.label(default = "//config:config_roslyn"),
    },
    toolchains = [config_common.toolchain_type(_TOOLCHAIN, mandatory = False)],
)
