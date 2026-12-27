"""C, C++, Objective-C, CUDA and QML real quality aspects."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:clang_syntax.bzl", "ClangSyntaxInfo", "TEXTUAL_EXTENSIONS", "clang_syntax_aspect", "staged_tidy_diagnostics", "windows_resource_files")
load("//cc/private/quality:nvcc_syntax.bzl", "NvccSyntaxInfo", "nvcc_syntax_aspect")
load("//core/quality:family_hooks.bzl", "skip_note", "stage", "without")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//core/quality/private:native_config_impl.bzl", "native_config_scratch_rel")

visibility(["//apple/private/...", "//core/quality", "//core/quality/testdata", "//cuda/private", "//erlang/tests/fixtures/negative", "//go/private/quality", "//ocaml/tests", "//qt/private", "//qt/tests/conformance", "//tools/testing/conformance", "//zig/private/quality"])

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
    propagation_predicate = language_helper_admits("cc"),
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
        "fallback": "@rules_dx//config:tool_qmlformat_default",
        "kind": "setting",
        "resources": "light",
    },
    "qmllint": {
        "fallback": "@rules_dx//config:tool_qmllint_default",
        "kind": "setting",
        "resources": "tiny",
    },
}

SHARD_SPECS = {
    "real_cc_lint": {
        "tool_requires": {
            "clang_tidy": [clang_syntax_aspect],
            "qmllint": [_qml_context_aspect],
        },
    },
    "real_cc_typecheck": {
        "doc": "Additive C/C++/Objective-C/CUDA typecheck family aspect (compiler -fsyntax-only replay, nvcc -cuda replay).",
        "tool_requires": {
            "clang_syntax": [clang_syntax_aspect],
            "nvcc_syntax": [nvcc_syntax_aspect],
            "qmllint": [_qml_context_aspect],
        },
    },
}

_NO_COMPILE = "the target has no C or C++ compile command; put them in a cc_library, which a Go target lists in cdeps, to check them"

_INCLUDED_ATTRS = ["textual_hdrs", "additional_compiler_inputs"]

_INCLUDED = "a file in " + " or ".join(_INCLUDED_ATTRS) + " does not compile by itself; it is checked in the sources that include it"

_ONLY_TEXTUAL = "the target has only files that other files include as text; they are checked in the targets that include them"

def _unchecked_reason(target, resolved, tool, what):
    """Returns why the target has nothing for a clang tool to check, or an empty string when it has."""
    if ClangSyntaxInfo in target:
        return ""
    if CcInfo not in target:
        return _NO_COMPILE
    if all([path.rpartition(".")[2] in TEXTUAL_EXTENSIONS for stage in resolved if stage["tool"] == tool for path in stage["sources"]]):
        return _ONLY_TEXTUAL
    fail(what + ": clang_syntax and clang_tidy need a cc_*, objc_* or cuda_* target with compile actions or workspace headers")

def _without_included(rule_files, resolved, tool):
    """Returns the stages with the files that only _INCLUDED_ATTRS list left out of the tool's stage, and the note that names them."""
    compiled = {f.short_path: True for name in ["srcs", "hdrs", "moc_hdrs", "non_arc_srcs"] for f in getattr(rule_files, name, [])}
    included = {f.short_path: True for name in _INCLUDED_ATTRS for f in getattr(rule_files, name, []) if f.short_path not in compiled}
    kept = []
    left_out = []
    for planned in resolved:
        paths = planned["sources"]
        if planned["tool"] == tool:
            left_out += [path for path in paths if path in included]
            paths = [path for path in paths if path not in included]
        if paths:
            kept.append(planned | {"sources": paths})
    notes = [skip_note(tool, left_out, _INCLUDED)] if left_out else []
    return kept, notes

def _runs(resolved, tool):
    return any([stage["tool"] == tool for stage in resolved])

def _clang_tidy_hook(target, ctx, resolved, _capability, what, shared):
    resolved, notes = _without_included(ctx.rule.files, resolved, "clang_tidy")
    if not _runs(resolved, "clang_tidy"):
        return real_context(resolved = resolved, notes = notes)
    unchecked = _unchecked_reason(target, resolved, "clang_tidy", what)
    if unchecked:
        return without(resolved, "clang_tidy", unchecked, notes)
    info = target[ClangSyntaxInfo]
    if info.tidy_error:
        fail(info.tidy_error)
    staged = [path for stage in resolved if stage["tool"] == "clang_tidy" for path in stage["sources"]]
    logs = staged_tidy_diagnostics(info, staged, shared.path_to_file)
    if not logs:
        return without(resolved, "clang_tidy", info.tidy_unsupported or "no source of the target runs clang_tidy; set lint = [\"+clang_tidy\"] for the language of the sources, such as objc, in a dx.tools tag to check them", notes)
    return real_context(resolved = resolved, notes = notes, upstream = logs, late_inputs = logs)

def _clang_syntax_hook(target, ctx, resolved, _capability, what, _shared):
    resolved, notes = _without_included(ctx.rule.files, resolved, "clang_syntax")
    if not _runs(resolved, "clang_syntax"):
        return real_context(resolved = resolved, notes = notes)
    unchecked = _unchecked_reason(target, resolved, "clang_syntax", what)
    if unchecked:
        return without(resolved, "clang_syntax", unchecked, notes)
    info = target[ClangSyntaxInfo]
    if not info.diagnostics:
        return without(resolved, "clang_syntax", "the target compiles only CUDA sources, which nvcc_syntax checks", notes)
    tool_files = []
    inputs = []
    for i in range(len(info.diagnostics)):
        inputs.append(info.diagnostics[i])
        stem = info.diagnostics[i].basename.rpartition(".")[0]
        stage(tool_files, inputs, "dx-clang-syntax/" + stem + "/exit", info.statuses[i])
        stage(tool_files, inputs, "dx-clang-syntax/" + stem + "/driver", info.driver)
    return real_context(resolved = resolved, notes = notes, upstream = info.diagnostics, late_tool_files = tool_files, late_inputs = inputs)

def _nvcc_syntax_hook(target, _ctx, resolved, _capability, _what, _shared):
    if NvccSyntaxInfo not in target:
        return without(resolved, "nvcc_syntax", "the target compiles no CUDA source; its headers are checked in the targets that include them")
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
    csrcs = getattr(ctx.rule.files, "csrcs", None)
    if csrcs:
        return struct(files = csrcs, error = "")
    if CcInfo not in target:
        return struct(files = srcs, error = "") if srcs != None and getattr(ctx.rule.attr, "cgo", False) else None
    hdrs = getattr(ctx.rule.files, "hdrs", None)
    non_arc_srcs = getattr(ctx.rule.files, "non_arc_srcs", None)
    if srcs == None and hdrs == None and non_arc_srcs == None:
        if hasattr(ctx.rule.files, "rc_files"):
            return struct(files = windows_resource_files(ctx.rule.files), error = "")
        return struct(files = [], error = "upstream cc target has no readable srcs, hdrs or non_arc_srcs; unsupported ownership is unchecked, not clean")
    files = []
    for group in [srcs, hdrs, non_arc_srcs] + [getattr(ctx.rule.files, name, None) for name in _INCLUDED_ATTRS]:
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

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "cc",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_cc_format_aspect = real_make_aspect(_CFG, "real_cc_format")

real_cc_lint_aspect = real_make_aspect(_CFG, "real_cc_lint")

real_cc_typecheck_aspect = real_make_aspect(_CFG, "real_cc_typecheck")
