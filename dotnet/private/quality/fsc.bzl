"""Replays the F# compilation of a target and records the fsc diagnostics."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo", "DotnetTargetingPackInfo")
load("@rules_dotnet//dotnet/private/sdk:packs.bzl", "SHARED_FRAMEWORKS")
load("//core:resources.bzl", "dx_node_resources")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "forwarded_upstream", "language_helper_admits", "single_target")
load(":tfm.bzl", "merged_tfm_info")

visibility(["//dotnet/..."])

_TOOLCHAIN = "@rules_dotnet//dotnet/toolchain:toolchain_type"

FSHARP_KINDS = ["fsharp_library", "fsharp_binary", "fsharp_test"]

FscInfo = provider(
    doc = "fsc diagnostics from compiling one F# target, one per target framework.",
    fields = {
        "logs": "list of File: fsc output per target framework.",
        "statuses": "list of File: fsc exit code per target framework.",
        "tfms": "list of string: target framework per entry, in ascending version order.",
    },
)

FsharpFrameworkInfo = provider(
    doc = "The shared frameworks, such as ASP.NET Core, that an F# target adds to the .NET runtime.",
    fields = {"refs": "list of File: the reference assemblies of these frameworks."},
)

_WARNON = [
    "1182",
    "3390",
    "3559",
    "3560",
    "3582",
]

def fsc_warnon_args(nowarn, compiler_options):
    """Returns flags for the off-by-default warnings dx turns on: unused value, malformed XML doc comment, type inferred as obj, copy-and-update of every field, function shadowing a union case. A code the target names in nowarn or compiler_options is left to the target."""
    return [
        "--warnon:" + code
        for code in _WARNON
        if code not in nowarn and "FS" + code not in nowarn and not any([code in option for option in compiler_options])
    ]

def _fsc_impl(target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind not in FSHARP_KINDS:
        merged = merged_tfm_info(attrs, FscInfo)
        return [merged] if merged != None else []

    toolchain = ctx.toolchains[_TOOLCHAIN]
    if toolchain == None:
        fail("fsc: " + str(target.label) + " needs a resolved rules_dotnet toolchain")
    tfm = attrs._target_framework[BuildSettingInfo].value
    fsc = toolchain.fsharp_compiler.files_to_run.executable
    runtime = toolchain.runtime.files_to_run.executable
    wrapper = ctx.rule.executable._compiler_wrapper

    compile_info = target[DotnetAssemblyCompileInfo]
    log = ctx.actions.declare_file("dx_fsc/%s/%s.log" % (target.label.name, tfm))
    status = ctx.actions.declare_file("dx_fsc/%s/%s.exit" % (target.label.name, tfm))

    args = ctx.actions.args()
    args.add_all(fsc_warnon_args(attrs.nowarn, attrs.compiler_options))
    args.add("%s/%s.out/%s.dll" % (log.dirname, tfm, compile_info.name), format = "--out:%s")
    args.add_all(attrs.warnings_as_errors, format_each = "--warnaserror-:%s")
    args.add_all(["--warnaserror-", "--embed-", "--debug-", "--flaterrors", "--consolecolors-"])
    args.set_param_file_format("multiline")
    args.use_param_file("@%s", use_always = True)

    inputs = depset(
        direct = [wrapper, runtime, fsc],
        transitive = [
            compile_info.compile_inputs,
            toolchain.runtime.default_runfiles.files,
            toolchain.fsharp_compiler.default_runfiles.files,
        ],
    )
    ctx.actions.run(
        mnemonic = "FSharpFsc",
        progress_message = "fsc diagnostics %{label}",
        executable = helper_target(ctx.attr._capture).files_to_run,
        arguments = ["capture", "--stdout", log.path, "--stderr", log.path, "--status", status.path, "--relativize", "--", wrapper.path, runtime.path, fsc.path, compile_info.compile_args, args],
        inputs = inputs,
        outputs = [log, status],
        env = {"DOTNET_CLI_HOME": runtime.dirname},
        resource_set = dx_node_resources,
        toolchain = _TOOLCHAIN,
    )
    return [FscInfo(logs = [log], statuses = [status], tfms = [tfm])]

fsc_aspect = aspect(
    implementation = _fsc_impl,
    doc = "Replays the F# compilation of a target and records the fsc diagnostics.",
    attr_aspects = ["upstream", "dx_tfm_variants"],
    propagation_predicate = language_helper_admits("dotnet"),
    attrs = {
        "_capture": helper_attr("capture"),
    },
    toolchains = [config_common.toolchain_type(_TOOLCHAIN, mandatory = False)],
)

_SHARED_FRAMEWORK_PACKS = [framework + ".Ref" for framework in SHARED_FRAMEWORKS]

def _fsharp_framework_impl(_target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind not in FSHARP_KINDS:
        upstream = forwarded_upstream(attrs, FsharpFrameworkInfo)
        return [upstream[FsharpFrameworkInfo]] if upstream != None else []
    return [FsharpFrameworkInfo(refs = [
        ref
        for pack in single_target(attrs._targeting_pack)[DotnetTargetingPackInfo].assembly_compile_infos
        if pack.name in _SHARED_FRAMEWORK_PACKS
        for ref in pack.refs
    ])]

fsharp_framework_aspect = aspect(
    implementation = _fsharp_framework_impl,
    doc = "Reads the shared frameworks that an F# target compiles against.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("dotnet"),
)
