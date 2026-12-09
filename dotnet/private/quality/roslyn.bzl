"""Compiles a C# target with the SDK analyzers and records the SARIF log."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_dotnet//dotnet/private:common.bzl", "collect_compile_info", "framework_preprocessor_symbols")
load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/quality:policy.bzl", "QualityPolicyInfo")
load("//core/quality:sources.bzl", "forwarded_upstream", "kinds_predicate", "single_target")
load("//core/quality/private:native_config_impl.bzl", "bound_config_targets", "policy_config_targets")

visibility("public")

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

def _is_csharp_compilation(attrs):
    return hasattr(attrs, "additionalfiles") and hasattr(attrs, "analyzer_configs") and hasattr(attrs, "_targeting_pack")

def tfm_sort_key(tfm):
    """Orders target frameworks by version, so net8.0 sorts before net10.0."""
    digits = ""
    for char in tfm.elems():
        if char.isdigit():
            digits += char
        elif char == "." or digits:
            break
    head = tfm.partition(".")[0]
    major = int(digits) if digits else 0
    if tfm.startswith("netstandard"):
        return (0, major, tfm)
    if tfm.startswith("net") and "." in tfm and head[3:].isdigit():
        return (2, major, tfm)
    return (1, major, tfm)

def _merged_roslyn(infos):
    by_tfm = {}
    for info in infos:
        for i in range(len(info.tfms)):
            if info.tfms[i] not in by_tfm:
                by_tfm[info.tfms[i]] = (info.sarifs[i], info.statuses[i], info.deps_maps[i])
    tfms = sorted(by_tfm.keys(), key = tfm_sort_key)
    return RoslynInfo(
        deps_maps = [by_tfm[tfm][2] for tfm in tfms],
        sarifs = [by_tfm[tfm][0] for tfm in tfms],
        statuses = [by_tfm[tfm][1] for tfm in tfms],
        tfms = tfms,
    )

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
        fail("roslyn: %s has no roslyn config; bind a roslyn_config or a policy with the dx base" % label)
    return target[DxNativeConfigInfo].config, target[DxNativeConfigInfo].closure

def _roslyn_impl(target, ctx):
    attrs = ctx.rule.attr
    if not _is_csharp_compilation(attrs):
        upstream = forwarded_upstream(attrs, RoslynInfo)
        if upstream == None:
            return []
        variants = getattr(attrs, "dx_tfm_variants", None) or []
        if type(variants) != "list":
            variants = [variants]
        infos = [upstream[RoslynInfo]] + [variant[RoslynInfo] for variant in variants if RoslynInfo in variant]
        return [_merged_roslyn(infos)]
    if getattr(attrs, "is_analyzer", False) or getattr(attrs, "is_language_specific_analyzer", False):
        return []

    toolchain = ctx.toolchains[_TOOLCHAIN]
    if toolchain == None:
        fail("roslyn: " + str(target.label) + " needs a resolved rules_dotnet toolchain")
    tfm = attrs._target_framework[BuildSettingInfo].value
    csc = toolchain.csharp_compiler.files_to_run.executable
    runtime = toolchain.runtime.files_to_run.executable
    worker = [f for f in ctx.attr._worker[DefaultInfo].default_runfiles.files.to_list() if f.basename in ("roslyn_worker.dll", "roslyn_worker.runtimeconfig.json")]
    worker_dll = [f for f in worker if f.extension == "dll"][0]

    assembly_name = getattr(attrs, "out", "") or target.label.name
    exports = getattr(attrs, "exports", [])
    (refs, _, analyzers, analyzers_csharp, _, _, compile_data, framework_files, _, _) = collect_compile_info(
        assembly_name,
        attrs.deps,
        single_target(attrs._targeting_pack),
        exports,
        toolchain.strict_deps[BuildSettingInfo].value,
    )

    sdk_analyzers = csc.path.replace("/Roslyn/bincore/csc.dll", "/Sdks/Microsoft.NET.Sdk/analyzers")
    level = _analysis_level(csc, tfm)

    sarif = ctx.actions.declare_file("dx_roslyn/%s/%s.sarif" % (target.label.name, tfm))
    status = ctx.actions.declare_file("dx_roslyn/%s/%s.exit" % (target.label.name, tfm))
    out_tree = ctx.actions.declare_directory("dx_roslyn/%s/%s.out" % (target.label.name, tfm))
    deps_map = ctx.actions.declare_file("dx_roslyn/%s/%s.deps.json" % (target.label.name, tfm))
    declared = ctx.actions.declare_file("dx_roslyn/%s/%s/_ReferenceTrimmer_DeclaredReferences.tsv" % (target.label.name, tfm))

    rows = []
    mapped = []
    for dep in attrs.deps:
        if DotnetAssemblyCompileInfo not in dep:
            continue
        paths = [ref.path for ref in dep[DotnetAssemblyCompileInfo].refs]
        if not paths:
            continue
        mapped.append({"label": str(dep.label), "refs": paths})
        rows += ["%s\tReference\t%s\t" % (path, dep.label) for path in paths]
    ctx.actions.write(declared, "".join([row + "\n" for row in rows]))
    assembly_info = ctx.actions.declare_file("dx_roslyn/%s/%s/AssemblyInfo.g.cs" % (target.label.name, tfm))
    ctx.actions.write(assembly_info, '[assembly: global::System.Reflection.AssemblyVersion("1.0.0.0")]\n')
    if "dx-keep" in attrs.tags:
        mapped = []
    ctx.actions.write(deps_map, json.encode({"package": target.label.package, "target": target.label.name.removesuffix("_upstream"), "deps": mapped}))
    trimmer = [f for f in ctx.files._reference_trimmer if f.basename == "ReferenceTrimmer.Analyzer.dll"]

    args = ctx.actions.args()
    args.add("--status", status)
    args.add("/nologo")
    args.add("/nostdlib+")
    args.add("/deterministic+")
    args.add("/target:library" if ctx.rule.kind == "csharp_library" else "/target:exe")
    args.add("/unsafe+" if attrs.allow_unsafe_blocks else "/unsafe-")
    args.add("/nullable:" + attrs.nullable)
    args.add("/warn:" + str(attrs.warning_level))
    if len(attrs.nowarn) > 0:
        args.add("/nowarn:" + ",".join(attrs.nowarn))
    args.add("/langversion:" + (attrs.langversion if attrs.langversion != "" else toolchain.dotnetinfo.csharp_default_version))
    configuration = "DEBUG" if ctx.var["COMPILATION_MODE"] in ["dbg", "fastbuild"] else "RELEASE"
    args.add_all(["TRACE", configuration] + framework_preprocessor_symbols(tfm) + list(attrs.defines), format_each = "/d:%s")
    args.add_all(depset(transitive = [framework_files, refs]), format_each = "/r:%s")
    args.add_all(analyzers, format_each = "/analyzer:%s")
    args.add_all(analyzers_csharp, format_each = "/analyzer:%s")
    args.add(sdk_analyzers + "/Microsoft.CodeAnalysis.NetAnalyzers.dll", format = "/analyzer:%s")
    args.add(sdk_analyzers + "/Microsoft.CodeAnalysis.CSharp.NetAnalyzers.dll", format = "/analyzer:%s")
    codestyle = csc.path.replace("/Roslyn/bincore/csc.dll", "/Sdks/Microsoft.NET.Sdk/codestyle/cs")
    args.add(codestyle + "/Microsoft.CodeAnalysis.CodeStyle.dll", format = "/analyzer:%s")
    args.add(codestyle + "/Microsoft.CodeAnalysis.CSharp.CodeStyle.dll", format = "/analyzer:%s")
    args.add(sdk_analyzers + "/build/config/analysislevel_" + level + "_default.globalconfig", format = "/analyzerconfig:%s")
    args.add_all(trimmer, format_each = "/analyzer:%s")
    config, config_closure = _bound_config(attrs, ctx, target.label)
    args.add(config, format = "/analyzerconfig:%s")
    args.add_all(ctx.rule.files.analyzer_configs, format_each = "/analyzerconfig:%s")
    args.add_all(ctx.rule.files.additionalfiles, format_each = "/additionalfile:%s")
    args.add(declared, format = "/additionalfile:%s")
    args.add("%s/%s.xml" % (out_tree.path, assembly_name), format = "/doc:%s")
    args.add("/warnaserror-")
    args.add_all(attrs.compiler_options)
    args.add("%s/%s.dll" % (out_tree.path, assembly_name), format = "/out:%s")
    args.add(sarif, format = "/errorlog:%s,version=2.1")
    args.add_all(ctx.rule.files.srcs)
    args.add(assembly_info)
    args.set_param_file_format("multiline")
    args.use_param_file("@%s", use_always = True)

    inputs = depset(
        direct = ctx.rule.files.srcs + ctx.rule.files.additionalfiles + ctx.rule.files.analyzer_configs + [runtime, csc, declared, assembly_info] + trimmer + worker,
        transitive = [
            config_closure,
            framework_files,
            refs,
            analyzers,
            analyzers_csharp,
            compile_data,
            toolchain.runtime.default_runfiles.files,
            toolchain.csharp_compiler.default_runfiles.files,
        ],
    )
    ctx.actions.run(
        mnemonic = "CSharpRoslyn",
        progress_message = "Roslyn analyzers %{label}",
        executable = runtime,
        arguments = [worker_dll.path, csc.path, args],
        inputs = inputs,
        outputs = [sarif, status, out_tree],
        env = {"DOTNET_CLI_HOME": runtime.dirname},
        execution_requirements = {
            "requires-worker-protocol": "json",
            "supports-workers": "1",
        },
        resource_set = dx_heavy_resources,
        toolchain = _TOOLCHAIN,
    )
    return [RoslynInfo(deps_maps = [deps_map], sarifs = [sarif], statuses = [status], tfms = [tfm])]

_PROPAGATED_KINDS = [
    "csharp_library",
    "csharp_binary",
    "csharp_test",
    "_csharp_library_forward",
    "_csharp_binary_forward",
    "_csharp_forward_test",
]

roslyn_aspect = aspect(
    implementation = _roslyn_impl,
    doc = "Compiles a C# target with the SDK analyzers and records the SARIF log.",
    attr_aspects = ["upstream", "dx_tfm_variants"],
    propagation_predicate = kinds_predicate(_PROPAGATED_KINDS),
    attrs = {
        "_worker": attr.label(
            default = "//dotnet/private/quality/tools/roslyn_worker:roslyn_worker_pinned",
            cfg = "exec",
            doc = "Hosts csc.dll in-process, one-shot or as a persistent worker.",
        ),
        "_reference_trimmer": attr.label(
            default = "@nuget.referencetrimmer//referencetrimmer:files",
            allow_files = True,
            doc = "ReferenceTrimmer analyzer that reports the deps no source uses.",
        ),
        "_policy": attr.label(
            default = "//config:workspace",
            providers = [QualityPolicyInfo],
        ),
        "_roslyn_config": attr.label(default = "//config:config_roslyn"),
    },
    toolchains = [config_common.toolchain_type(_TOOLCHAIN, mandatory = False)],
)
