"""C, C++, Objective-C, CUDA and QML real quality aspects."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:clang_syntax.bzl", "CLANG_SYNTAX_MNEMONICS", "ClangSyntaxInfo", "clang_syntax_aspect", "staged_tidy_diagnostics", "windows_resource_files")
load("//cc/private/quality:nvcc_syntax.bzl", "NvccSyntaxInfo", "nvcc_syntax_aspect")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_tools_of_classes")
load("//core/quality:sources.bzl", "quality_helper_admits")
load("//core/quality/private:native_config_impl.bzl", "native_config_scratch_rel")

visibility(["//apple/private/...", "//core/quality", "//core/quality/testdata", "//cuda/private", "//erlang/tests/fixtures/negative", "//go/private/quality", "//ocaml/tests", "//qt/private", "//qt/tests/conformance", "//tools/testing/conformance", "@dx_quality//..."])

_QML_CONTEXT_EXTENSIONS = ["qml", "qmltypes", "js", "mjs"]

_QML_CONTEXT_ATTRS = ["srcs", "data", "qml_srcs", "generated"]

QmlContextInfo = provider(
    doc = "QML import context files reachable through deps.",
    fields = {"files": "depset[File]: qmldir, qml, qmltypes and js files."},
)

def _qml_context_impl(target, ctx):
    if target.label.repo_name != "":
        return [QmlContextInfo(files = depset())]
    direct = [
        f
        for attr in _QML_CONTEXT_ATTRS
        for f in getattr(ctx.rule.files, attr, [])
        if f.basename == "qmldir" or f.extension in _QML_CONTEXT_EXTENSIONS
    ]
    deps = getattr(ctx.rule.attr, "deps", [])
    if type(deps) != "list":
        deps = [deps]
    transitive = [
        dep[QmlContextInfo].files
        for dep in deps
        if type(dep) == "Target" and QmlContextInfo in dep
    ]
    return [QmlContextInfo(files = depset(direct, transitive = transitive))]

_qml_context_aspect = aspect(
    implementation = _qml_context_impl,
    doc = "Collects QML import context files through deps.",
    attr_aspects = ["deps"],
    propagation_predicate = quality_helper_admits("cc"),
    provides = [QmlContextInfo],
)

TOOLS = {
    "clang_format": {
        "kind": "file",
        "resources": "light",
    },
    "clang_syntax": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "clang_tidy": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "nvcc_syntax": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "qmlformat": {
        "fallback": "@rules_dx//config:tool_qmlformat_fallback",
        "kind": "setting",
        "resources": "light",
    },
    "qmllint": {
        "fallback": "@rules_dx//config:tool_qmllint_default",
        "kind": "setting",
        "resources": "tiny",
    },
}

_LINT_ASPECTS = {
    "clang_tidy": clang_syntax_aspect,
    "qmllint": _qml_context_aspect,
}

_TYPECHECK_ASPECTS = {
    "clang_syntax": clang_syntax_aspect,
    "nvcc_syntax": nvcc_syntax_aspect,
    "qmllint": _qml_context_aspect,
}

def _aspects_of(tools, aspects):
    return [tool_aspect for tool, tool_aspect in aspects.items() if tool in tools]

def _shard_specs(tools):
    """Returns what the shards of the tools have beyond the tools."""
    return {
        "real_cc_lint": {
            "replayed_mnemonics": CLANG_SYNTAX_MNEMONICS,
            "requires": _aspects_of(tools, _LINT_ASPECTS),
        },
        "real_cc_typecheck": {
            "doc": "Additive C/C++/Objective-C/CUDA typecheck family aspect (compiler -fsyntax-only replay, nvcc -cuda replay).",
            "replayed_mnemonics": CLANG_SYNTAX_MNEMONICS,
            "requires": _aspects_of(tools, _TYPECHECK_ASPECTS),
        },
    }

_NO_COMPILE = "the target has no C or C++ compile command; put them in a cc_library, which a Go target lists in cdeps, to check them"

def _clang_info(target, what):
    if ClangSyntaxInfo not in target:
        if CcInfo not in target:
            return None
        fail(what + ": clang_syntax and clang_tidy need a cc_*, objc_* or cuda_* target with compile actions or workspace headers")
    return target[ClangSyntaxInfo]

def _clang_tidy_hook(target, _ctx, resolved, _capability, what, shared):
    info = _clang_info(target, what)
    if info == None:
        return without(resolved, "clang_tidy", _NO_COMPILE)
    if info.tidy_error:
        fail(info.tidy_error)
    staged = [path for stage in resolved if stage["tool"] == "clang_tidy" for path in stage["sources"]]
    logs = staged_tidy_diagnostics(info, staged, shared.path_to_file)
    if not logs:
        return without(resolved, "clang_tidy", "no source of the target runs clang_tidy; set lint = [\"+clang_tidy\"] for the language of the sources, such as objc, in a dx.tools tag to check them")
    return real_context(upstream = logs, late_inputs = logs)

def _clang_syntax_hook(target, _ctx, resolved, _capability, what, _shared):
    info = _clang_info(target, what)
    if info == None:
        return without(resolved, "clang_syntax", _NO_COMPILE)
    tool_files = []
    inputs = []
    for i in range(len(info.diagnostics)):
        inputs.append(info.diagnostics[i])
        stem = info.diagnostics[i].basename.rpartition(".")[0]
        stage(tool_files, inputs, "dx-clang-syntax/" + stem + "/exit", info.statuses[i])
        stage(tool_files, inputs, "dx-clang-syntax/" + stem + "/driver", info.driver)
    return real_context(upstream = info.diagnostics, late_tool_files = tool_files, late_inputs = inputs)

def _nvcc_syntax_hook(target, _ctx, resolved, _capability, what, _shared):
    if NvccSyntaxInfo not in target:
        fail(what + ": nvcc_syntax needs a cuda_library or cuda_objects target with a CudaCompile action (a header-only library has none)")
    info = target[NvccSyntaxInfo]
    if info.skipped:
        return without(resolved, "nvcc_syntax", info.skipped)
    tool_files = []
    inputs = []
    for i in range(len(info.diagnostics)):
        inputs.append(info.diagnostics[i])
        stem = info.diagnostics[i].basename.rpartition(".")[0]
        stage(tool_files, inputs, "dx-nvcc-syntax/" + stem + "/exit", info.statuses[i])
    return real_context(upstream = info.diagnostics, late_tool_files = tool_files, late_inputs = inputs)

def _qmllint_hook(target, _ctx, _resolved, _capability, _what, _shared):
    context_files = list(target[DefaultInfo].files.to_list())
    if QmlContextInfo in target:
        context_files.extend(target[QmlContextInfo].files.to_list())
    pairs = []
    for f in context_files:
        ws_path = native_config_scratch_rel(f.short_path)
        if ws_path == None:
            continue
        if f.basename != "qmldir" and f.extension not in _QML_CONTEXT_EXTENSIONS:
            continue
        pairs.append((ws_path, f, False))
    return real_context(resolve_pairs = pairs)

def _cc_sources(target, ctx):
    srcs = getattr(ctx.rule.files, "srcs", None)
    if CcInfo not in target:
        return struct(files = srcs, error = "") if srcs != None and getattr(ctx.rule.attr, "cgo", False) else None
    hdrs = getattr(ctx.rule.files, "hdrs", None)
    non_arc_srcs = getattr(ctx.rule.files, "non_arc_srcs", None)
    if srcs == None and hdrs == None and non_arc_srcs == None:
        if hasattr(ctx.rule.files, "rc_files"):
            return struct(files = windows_resource_files(ctx.rule.files), error = "")
        return struct(files = [], error = "upstream cc target has no readable srcs, hdrs or non_arc_srcs; unsupported ownership is unchecked, not clean")
    files = []
    for group in [srcs, hdrs, non_arc_srcs]:
        if group != None:
            files.extend(group)
    return struct(files = files, error = "")

RECOGNIZER = _cc_sources

HOOK_ORDER = ["clang_syntax", "clang_tidy", "nvcc_syntax", "qmllint"]

HOOKS = {
    "clang_syntax": _clang_syntax_hook,
    "clang_tidy": _clang_tidy_hook,
    "nvcc_syntax": _nvcc_syntax_hook,
    "qmllint": _qmllint_hook,
}

def _config(tools):
    return real_config(
        tools = tools,
        shard_specs = _shard_specs(tools),
        shard = "cc",
        hook_order = [tool for tool in HOOK_ORDER if tool in tools],
        context_hooks = {tool: hook for tool, hook in HOOKS.items() if tool in tools},
        source_recognizers = [RECOGNIZER],
    )

_CFG = _config(TOOLS)

MEMBER = real_member(_CFG)

C_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["c", "cpp"])))

CUDA_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["c", "cpp", "cuda"])))

QT_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["c", "cpp", "qml"])))

real_cc_format_aspect = real_make_aspect(_CFG, "real_cc_format")

real_cc_lint_aspect = real_make_aspect(_CFG, "real_cc_lint")

real_cc_typecheck_aspect = real_make_aspect(_CFG, "real_cc_typecheck")
