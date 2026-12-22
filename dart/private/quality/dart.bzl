"""Dart real quality aspects."""

load("//core/quality:dart_context.bzl", "DART_ANALYZE", "DART_FORMAT", "dart_config_packages", "dart_external_root", "dart_merge_packages", "dart_package_entry", "dart_pubspec_stubs")
load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_config_targets", "real_context", "real_make_aspect", "real_member", "real_resolve_list", "real_search_list", "real_target_tool")
load("//dart/private:dart_config.bzl", "DartConfigInfo")
load("//dart/private:providers.bzl", "DartAnalyzableInfo", "DartInfo", "DartSummaryAnalyzerInfo")

visibility(["//core/quality/testdata", "//dart/tests", "//flutter/tests/conformance", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "dart": {
        "config": real_config_flag("//config:config_dart"),
        "kind": "setting",
        "resources": "medium",
        "shard": "dart",
        "target_tool": real_target_tool("dart_library, dart_binary or dart_test", "@rules_dx//dart:defs.bzl", "@rules_dx//config:tool_dart_fallback"),
    },
}

_SUMMARY_ANALYZER_ATTRS = {
    "_dart_summary_analyzer": attr.label(
        default = "@rules_dart//dart/private:summary_analyzer",
        providers = [DartSummaryAnalyzerInfo],
        cfg = "exec",
        doc = "The rules_dart summary analyzer, which reads every dependency and the SDK from their summaries.",
    ),
}

SHARD_SPECS = {
    "real_dart_format": {
        "capability": "format",
        "doc": "Additive Dart format family aspect (dart format).",
        "shard": "dart",
    },
    "real_dart_lint": {
        "capability": "lint",
        "doc": "Additive Dart lint family aspect (dart analyze).",
        "extra_attrs": _SUMMARY_ANALYZER_ATTRS,
        "shard": "dart",
    },
    "real_dart_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Dart typecheck family aspect (dart analyze).",
        "extra_attrs": _SUMMARY_ANALYZER_ATTRS,
        "shard": "dart",
    },
}

_DART_PACKAGE_CONFIG_REL = ".dart_tool/package_config.json"
_DART_OPTIONS_REL = "analysis_options.yaml"
_DART_FETCHED_PACKAGES_REL = "fetched_packages.txt"
_SUMMARY_ANALYZER = "summary_analyzer"

def _dart_info(target, what):
    if DartAnalyzableInfo in target:
        return target[DartAnalyzableInfo].dart_info
    if DartInfo in target:
        return target[DartInfo]
    fail(what + ": dart needs a dart_library, dart_binary or dart_test target")

def _lines(ctx):
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    return args

def _write_pubspec_stub(ctx, output, stub):
    """Writes a stub pubspec that depends on every other package; its own name is commented out, because pub forbids a dependency on itself, so all stubs share one depset of names."""
    lines = _lines(ctx)
    lines.add(stub.header)
    if stub.own_name_first != None:
        lines.add_joined(stub.own_name_first, join_with = "\n", format_each = "  %s: any", format_joined = "dependencies:\n#%s")
    ctx.actions.write(output, lines)

def _dart_context(target, ctx, what, capability, config_packages = []):
    """Writes the package config that gives each Dart file the language version Dart itself would use, and returns it with the packages it lists."""
    info = _dart_info(target, what)
    mode = DART_FORMAT if capability == "format" else DART_ANALYZE
    packages = info.transitive_packages.to_list()
    if mode == DART_ANALYZE:
        packages = dart_merge_packages(packages, config_packages)
    config = ctx.actions.declare_file(target.label.name + "-dart-package-config-" + capability + ".json")
    entries = _lines(ctx)
    entries.add_joined(dart_config_packages(packages, mode), join_with = ",", map_each = dart_package_entry, format_joined = '{"configVersion":2,"packages":[%s]}', omit_if_empty = False)
    ctx.actions.write(config, entries)
    options = ctx.actions.declare_file(target.label.name + "-dart-analysis-options-" + capability + ".yaml")
    ctx.actions.write(output = options, content = "")
    stubs = []
    if mode == DART_ANALYZE:
        for index, stub in enumerate(dart_pubspec_stubs(packages)):
            output = ctx.actions.declare_file("%s-dart-pubspec-%s-%d.yaml" % (target.label.name, capability, index))
            _write_pubspec_stub(ctx, output, stub)
            stubs.append((stub.path, output))
    return (packages, config, options, stubs)

def _dart_ws_path(f):
    """The scratch path of f, with external packages under _external/, or None when it climbs out."""
    ws_path = f.short_path
    if ws_path.startswith("../"):
        ws_path = dart_external_root(ws_path)
    if ".." in ws_path.split("/"):
        return None
    return ws_path

def _dart_src_line(f):
    if f.extension != "dart":
        return None
    ws_path = _dart_ws_path(f)
    if ws_path == None:
        return None
    return ws_path + "\t" + f.path

def _exec_path(f):
    return f.path

def _dart_summaries(ctx, info):
    """The summary analyzer and the SDK and dependency summaries info's own files analyze against, or None when rules_dart has none for it (summaries off, an SDK with no analyzer, a rule that declares none), and analysis reads every dependency from source as `dart analyze` does."""
    analyzer = ctx.attr._dart_summary_analyzer[DartSummaryAnalyzerInfo]
    summaries = getattr(info, "summaries", None)
    if not analyzer.enabled or analyzer.error != None or summaries == None or summaries.error != None:
        return None
    return struct(
        tool = analyzer.tool,
        files = depset([summaries.sdk or analyzer.sdk_summary], transitive = [summaries.deps], order = "preorder"),
    )

def _dart_hook(target, ctx, _resolved, capability, what, _shared):
    config_packages = []
    config_files = []
    if capability != "format":
        dart_config = real_config_targets(ctx, ["dart"], what).get("dart")
        if dart_config and DartConfigInfo in dart_config:
            config_packages.extend(dart_config[DartConfigInfo].packages.to_list())
            config_files.extend(dart_config[DartConfigInfo].srcs.to_list())
            config_files.extend(dart_config[DartConfigInfo].resources.to_list())
    (packages, package_config, dart_options, stubs) = _dart_context(target, ctx, what, capability, config_packages)

    pairs = []
    resolve_lists = []
    reserved = []
    fetched = None
    search_lists = []
    run_tools = []
    tool_options = {}
    if capability != "format":
        dart_info = _dart_info(target, what)
        summaries = _dart_summaries(ctx, dart_info)
        if summaries == None:
            resolve_lists.append(real_resolve_list(dart_info.transitive_srcs, map_each = _dart_src_line))
            embedders = [f for f in dart_info.transitive_resources.to_list() if f.basename == "_embedder.yaml"]
        else:
            resolve_lists.append(real_resolve_list(depset([f for f in dart_info.srcs if not f.short_path.startswith("../")]), map_each = _dart_src_line))
            embedders = []
            fetched = ctx.actions.declare_file(target.label.name + "-dart-fetched-packages-" + capability + ".txt")
            fetched_names = _lines(ctx)
            fetched_names.add_all(sorted({pkg.package_name: True for pkg in packages if getattr(pkg, "fetched_identity", None) != None}))
            ctx.actions.write(fetched, fetched_names)
            reserved.append((_DART_FETCHED_PACKAGES_REL, "the fetched package list collides with the staged source " + _DART_FETCHED_PACKAGES_REL))
            search_lists.append(real_search_list(summaries.files, _exec_path))
            run_tools.append((_SUMMARY_ANALYZER, summaries.tool))
            tool_options = {"args": [summaries.tool.executable]}
        for f in embedders + config_files:
            ws_path = _dart_ws_path(f)
            if ws_path != None:
                pairs.append((ws_path, f, False))
        for (stub_path, _) in stubs:
            reserved.append((stub_path, "generated pubspec stub collides with the staged source " + stub_path))

    def _with_config(hint, config_rel):
        options = dart_options
        tool_files = []
        inputs = []
        if hint != None:
            options = hint.config
        else:
            inputs.append(options)
        if config_rel != _DART_OPTIONS_REL:
            tool_files.append((_DART_OPTIONS_REL, options))
        stage(tool_files, inputs, _DART_PACKAGE_CONFIG_REL, package_config)
        if fetched != None:
            stage(tool_files, inputs, _DART_FETCHED_PACKAGES_REL, fetched)
        for (stub_path, stub) in stubs:
            if stub_path == config_rel:
                fail(what + ": generated pubspec stub collides with the config " + stub_path)
            stage(tool_files, inputs, stub_path, stub)
        return struct(tool_files = tool_files, inputs = inputs)

    return real_context(
        resolve_pairs = pairs,
        resolve_lists = resolve_lists,
        reserved = reserved,
        with_config = _with_config,
        search_lists = search_lists,
        run_tools = run_tools,
        options = tool_options,
    )

HOOK_ORDER = ["dart"]

HOOKS = {"dart": _dart_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_dart_format_aspect = real_make_aspect(_CFG, "real_dart_format")

real_dart_lint_aspect = real_make_aspect(_CFG, "real_dart_lint")

real_dart_typecheck_aspect = real_make_aspect(_CFG, "real_dart_typecheck")
