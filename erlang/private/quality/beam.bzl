"""Erlang and Elixir real quality aspects."""

load("//core/quality:family_hooks.bzl", "not_planned", "stage", "without")
load("//core/quality:quality_tool.bzl", "quality_tool_binary")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_tools_of_classes")
load("//erlang/private:providers.bzl", "BeamInfo", "DialyzerToolInfo")
load("//erlang/private/quality:elixirc.bzl", "ELIXIRC_KINDS", "ElixircInfo", "elixirc_aspect")
load("//erlang/private/quality:erlc.bzl", "ERLC_KINDS", "ErlcInfo", "erlc_aspect")

visibility(["//core/quality", "//core/quality/testdata", "//elixir/private", "//elixir/tests", "//erlang/tests", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "credo": {
        "fallback": "@rules_dx//config:tool_credo_default",
        "kind": "setting",
        "resources": "medium",
        "shard": "elixir",
    },
    "dialyzer": {
        "fallback": "@rules_dx//config:tool_dialyzer_default",
        "kind": "setting",
        "resources": "heavy",
    },
    "elixirc": {
        "kind": "upstream",
        "resources": "medium",
    },
    "elvis": {
        "fallback": "@rules_dx//config:tool_elvis_default",
        "kind": "setting",
        "resources": "medium",
    },
    "erlc": {
        "kind": "upstream",
        "resources": "medium",
    },
    "erlfmt": {
        "fallback": "@rules_dx//config:tool_erlfmt_default",
        "kind": "setting",
        "resources": "medium",
    },
    "mix_format": {
        "fallback": "@rules_dx//config:tool_mix_format_default",
        "kind": "setting",
        "resources": "medium",
        "shard": "elixir",
    },
}

_APPS_ONLY = "it checks only the modules of an erlang_app or elixir_app; put the code to check in one"

def _without_app(ctx, resolved, tool):
    """Context that drops a tool that checks compiled modules, with a note unless the target is an elixir_library, which compiles nothing."""
    if ctx.rule.kind == "elixir_library":
        return not_planned(resolved, tool)
    return without(resolved, tool, _APPS_ONLY)

def _stage_beams(target, prefix, tool_files, inputs):
    """Stages the owned beams, the compiler's own beams and the other dependency beams."""
    code = sorted(target[BeamInfo].code, key = lambda f: f.basename)
    owned = sorted(target[BeamInfo].owned.to_list(), key = lambda f: f.short_path)
    owned_paths = {f.path: True for f in owned}
    aux = [f for f in sorted(target[BeamInfo].deps.to_list(), key = lambda f: f.short_path) if f.path not in owned_paths]
    for index, beam in enumerate(owned):
        stage(tool_files, inputs, "%s/owned/%d/%s" % (prefix, index, beam.basename), beam)
    for beam in code:
        stage(tool_files, inputs, prefix + "/pa/" + beam.basename, beam)
    seen_aux = {}
    for index, beam in enumerate(aux):
        if beam.path in seen_aux:
            continue
        seen_aux[beam.path] = True
        stage(tool_files, inputs, "%s/aux/%d/%s" % (prefix, index, beam.basename), beam)

def _dialyzer_hook(target, ctx, resolved, _capability, what, _shared):
    if BeamInfo not in target or len(target[BeamInfo].owned.to_list()) == 0:
        return _without_app(ctx, resolved, "dialyzer")
    tool_target = quality_tool_binary(ctx.attr._dialyzer, "dialyzer")
    if DialyzerToolInfo not in tool_target:
        fail(what + ": dialyzer needs PLTs; set --@rules_dx//config:tool_dialyzer=@rules_dx//config:tool_dialyzer_default")

    plts = []
    seen_plts = {}
    for plt in tool_target[DialyzerToolInfo].plts + target[BeamInfo].plts:
        if plt.path not in seen_plts:
            seen_plts[plt.path] = True
            plts.append(plt)
    tool_files = []
    inputs = []
    for index, plt in enumerate(plts):
        stage(tool_files, inputs, "dx-dialyzer/plt/%s-%s" % (("000" + str(index))[-3:], plt.basename), plt)
    beams = []
    _stage_beams(target, "dx-dialyzer", tool_files, beams)
    inputs.extend(beams)
    return real_context(early_inputs = beams, tool_files = tool_files, inputs = inputs)

def _compiler_log_hook(tool, info):
    """Returns the context hook that hands `tool` the compiler logs and exit codes `info` recorded."""

    def hook(target, ctx, resolved, _capability, _what, _shared):
        if info not in target:
            return _without_app(ctx, resolved, tool)
        recorded = target[info]
        tool_files = []
        inputs = []
        for log, name, status in zip(recorded.logs, recorded.names, recorded.statuses):
            inputs.append(log)
            stage(tool_files, inputs, "dx-%s/%s/exit" % (tool, name), status)
        return real_context(upstream = recorded.logs, late_tool_files = tool_files, late_inputs = inputs)

    return hook

HOOK_ORDER = ["dialyzer", "erlc", "elixirc"]

HOOKS = {
    "dialyzer": _dialyzer_hook,
    "erlc": _compiler_log_hook("erlc", ErlcInfo),
    "elixirc": _compiler_log_hook("elixirc", ElixircInfo),
}

_REPLAYS = {
    "erlc": (ERLC_KINDS, erlc_aspect),
    "elixirc": (ELIXIRC_KINDS, elixirc_aspect),
}

def _config(tools):
    replays = [replay for tool, replay in _REPLAYS.items() if tool in tools]
    return real_config(
        tools = tools,
        shard_specs = {
            "real_erlang_typecheck": {
                "replayed_kinds": [kind for kinds, _ in replays for kind in kinds],
                "requires": [compile_aspect for _, compile_aspect in replays],
            },
        },
        shard = "erlang",
        hook_order = [tool for tool in HOOK_ORDER if tool in tools],
        context_hooks = {tool: hook for tool, hook in HOOKS.items() if tool in tools},
    )

_CFG = _config(TOOLS)

MEMBER = real_member(_CFG)

ELIXIR_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["elixir"])))

ERLANG_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["erlang"])))

real_elixir_format_aspect = real_make_aspect(_CFG, "real_elixir_format")

real_elixir_lint_aspect = real_make_aspect(_CFG, "real_elixir_lint")

real_erlang_format_aspect = real_make_aspect(_CFG, "real_erlang_format")

real_erlang_lint_aspect = real_make_aspect(_CFG, "real_erlang_lint")

real_erlang_typecheck_aspect = real_make_aspect(_CFG, "real_erlang_typecheck")
