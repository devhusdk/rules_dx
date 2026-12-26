"""C# and F# real quality aspects."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyRuntimeInfo")
load("//core/quality:family_hooks.bzl", "stage", "upstream_files", "without")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_tools_of_classes")
load("//dotnet/private:symbols.bzl", "fsharp_compile_defines")
load("//dotnet/private/quality:fsc.bzl", "FSHARP_KINDS", "FscInfo", "FscUnsupportedInfo", "fsc_aspect")
load("//dotnet/private/quality:roslyn.bzl", "CSharpAnalyzerInfo", "RoslynInfo", "is_csharp_compilation", "roslyn_aspect")

visibility(["//core/quality/testdata", "//csharp/private", "//csharp/tests", "//fsharp/private", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "csharpier": {
        "kind": "executable",
        "resources": "light",
    },
    "fantomas": {
        "kind": "executable",
        "resources": "light",
    },
    "fsharplint": {
        "kind": "executable",
        "resources": "node",
    },
    "csc": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "fsc": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "roslyn": {
        "kind": "upstream",
        "resources": "heavy",
    },
}

def _fsharplint_context(target, ctx, what):
    """Returns the dependency assemblies and the compile context file for one F# target."""
    if DotnetAssemblyRuntimeInfo not in target:
        fail(what + ": fsharplint needs the compiled dependency assemblies of this target")
    if not (hasattr(ctx.rule.attr, "defines") and hasattr(ctx.rule.attr, "target_frameworks") and hasattr(ctx.rule.attr, "_target_framework")):
        fail(what + ": fsharplint needs an fsharp_* target with compile symbols")
    runtime = target[DotnetAssemblyRuntimeInfo]
    seen = {lib.basename: True for lib in runtime.libs}
    refs = []
    for info in runtime.deps.to_list():
        for lib in info.libs:
            if lib.basename.endswith(".dll") and lib.basename not in seen:
                seen[lib.basename] = True
                refs.append(lib)
    context = ctx.actions.declare_file(target.label.name + "-fsharplint-context.json")
    ctx.actions.write(
        output = context,
        content = json.encode({
            "assembly": runtime.name,
            "defines": fsharp_compile_defines(ctx.rule.attr._target_framework[BuildSettingInfo].value, ctx.rule.attr.target_frameworks, ctx.rule.attr.defines),
            "langversion": ctx.rule.attr.langversion,
            "refs": ["dx-fsharplint/ref/%d-%s" % (index, lib.basename) for index, lib in enumerate(refs)],
            "sources": [f.short_path for f in ctx.rule.files.srcs],
        }),
    )
    return (refs, context)

def _fsharplint_hook(target, ctx, _resolved, _capability, what, _shared):
    (refs, context) = _fsharplint_context(target, ctx, what)
    tool_files = []
    inputs = []
    for index, lib in enumerate(refs):
        stage(tool_files, inputs, "dx-fsharplint/ref/%d-%s" % (index, lib.basename), lib)
    stage(tool_files, inputs, "dx-fsharplint/context.json", context)
    return real_context(tool_files = tool_files, inputs = inputs)

def _csharp_compile_hook(tool):
    def _hook(target, ctx, resolved, capability, what, shared):
        if CSharpAnalyzerInfo in target:
            return without(resolved, tool, "the target is a compiler analyzer")
        return _roslyn_hook(target, ctx, resolved, capability, what, shared)

    return _hook

def _roslyn_hook(target, _ctx, _resolved, _capability, what, _shared):
    if RoslynInfo not in target:
        fail(what + ": roslyn and csc need a csharp_* target compiled with the SDK analyzers")
    info = target[RoslynInfo]
    tool_files = []
    inputs = []
    for i in range(len(info.tfms)):
        inputs.append(info.sarifs[i])
        stage(tool_files, inputs, "dx-roslyn/" + info.tfms[i] + "/deps.json", info.deps_maps[i])
        stage(tool_files, inputs, "dx-roslyn/" + info.tfms[i] + "/exit", info.statuses[i])
    return real_context(upstream = info.sarifs, late_tool_files = tool_files, late_inputs = inputs)

def _fsc_hook(target, _ctx, _resolved, _capability, what, _shared):
    if FscUnsupportedInfo in target:
        fail(what + ": fsc is unavailable: " + target[FscUnsupportedInfo].reason)
    if FscInfo not in target:
        fail(what + ": fsc needs an fsharp_* target")
    info = target[FscInfo]
    tool_files = []
    inputs = []
    for i in range(len(info.tfms)):
        inputs.append(info.logs[i])
        stage(tool_files, inputs, "dx-fsc/" + info.tfms[i] + "/exit", info.statuses[i])
    return real_context(upstream = info.logs, late_tool_files = tool_files, late_inputs = inputs)

HOOK_ORDER = ["fsharplint", "roslyn", "csc", "fsc"]

HOOKS = {
    "csc": _csharp_compile_hook("csc"),
    "fsc": _fsc_hook,
    "fsharplint": _fsharplint_hook,
    "roslyn": _csharp_compile_hook("roslyn"),
}

def _dotnet_sources(_target, ctx):
    """Recognizes a plain C# or F# target by the attributes and rule kinds that the compile aspects read."""
    if is_csharp_compilation(ctx.rule.attr):
        return upstream_files(ctx.rule.files.srcs, "csharp", [("csharp", "cs")])
    if ctx.rule.kind in FSHARP_KINDS:
        return upstream_files(getattr(ctx.rule.files, "srcs", None), "fsharp", [("fsharp", ["fs", "fsi"])])
    return None

RECOGNIZER = _dotnet_sources

_COMPILE_ASPECTS = {
    "real_dotnet_lint": {"roslyn": roslyn_aspect},
    "real_dotnet_typecheck": {"csc": roslyn_aspect, "fsc": fsc_aspect},
}

def _config(tools):
    return real_config(
        tools = tools,
        shard_specs = {
            shard: {"requires": [compile_aspect for tool, compile_aspect in aspects.items() if tool in tools]}
            for shard, aspects in _COMPILE_ASPECTS.items()
        },
        shard = "dotnet",
        hook_order = [tool for tool in HOOK_ORDER if tool in tools],
        context_hooks = {tool: hook for tool, hook in HOOKS.items() if tool in tools},
        source_recognizers = [RECOGNIZER],
    )

_CFG = _config(TOOLS)

MEMBER = real_member(_CFG)

CSHARP_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["csharp"])))

FSHARP_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["fsharp"])))

real_dotnet_format_aspect = real_make_aspect(_CFG, "real_dotnet_format")

real_dotnet_lint_aspect = real_make_aspect(_CFG, "real_dotnet_lint")

real_dotnet_typecheck_aspect = real_make_aspect(_CFG, "real_dotnet_typecheck")
