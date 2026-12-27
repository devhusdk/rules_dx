"""Replays the erlc compilation of a target and records the compiler warnings."""

load("//core:resources.bzl", "dx_medium_resources")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//erlang/private:compile.bzl", "ErlcInputsInfo", "erlc_arguments")

visibility(["//erlang/..."])

_ERLC_KINDS = {"_erlang_app_info": "beam", "elixir_app_info": "erlang"}

_TOOLCHAIN = Label("//erlang:exec_toolchain_type")

ErlcInfo = provider(
    doc = "erlc output from compiling the sources of one erlang_bytecode target.",
    fields = {
        "logs": "list of File: erlc output per erlang_bytecode target.",
        "names": "list of string: the target name per entry.",
        "statuses": "list of File: erlc exit code per entry.",
    },
)

def merged_logs(info, infos):
    """Returns `infos` joined into one `info` provider, or nothing when there are none."""
    if not infos:
        return []
    return [info(
        logs = [log for part in infos for log in part.logs],
        names = [name for part in infos for name in part.names],
        statuses = [status for part in infos for status in part.statuses],
    )]

def _replay(ctx, bytecode):
    info = bytecode[ErlcInputsInfo]
    name = bytecode.label.name
    log = ctx.actions.declare_file("dx_erlc/%s/%s.log" % (name, name))
    status = ctx.actions.declare_file("dx_erlc/%s/%s.exit" % (name, name))
    escript = helper_target(ctx.attr._escript)[DefaultInfo].files_to_run
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    args.add(log, format = "--log=%s")
    args.add(status, format = "--status=%s")
    args.add(log, format = "--out=%s.beams")
    erlc_arguments(args, info, [opt for opt in info.opts if opt not in ["+warnings_as_errors", "-Werror"]])
    ctx.actions.run(
        mnemonic = "ErlcWarnings",
        progress_message = "erlc diagnostics %{label}",
        executable = escript,
        arguments = [args],
        tools = [escript],
        inputs = depset([ctx.file._driver] + info.srcs + info.hdrs + info.beam, transitive = [info.staged]),
        outputs = [log, status],
        execution_requirements = {"supports-path-mapping": ""},
        resource_set = dx_medium_resources,
        toolchain = _TOOLCHAIN,
    )
    return ErlcInfo(logs = [log], names = [name], statuses = [status])

def _erlc_impl(_target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind in _ERLC_KINDS:
        if ctx.toolchains[_TOOLCHAIN] == None:
            return []
        infos = [_replay(ctx, beam) for beam in getattr(attrs, _ERLC_KINDS[ctx.rule.kind]) if ErlcInputsInfo in beam]
    else:
        upstream = getattr(attrs, "upstream", None)
        targets = upstream if type(upstream) == "list" else [upstream] if upstream != None else []
        infos = [t[ErlcInfo] for t in targets if ErlcInfo in t]
    return merged_logs(ErlcInfo, infos)

erlc_aspect = aspect(
    implementation = _erlc_impl,
    doc = "Replays the erlc compilation of a target and records the compiler warnings.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("beam"),
    attrs = {
        "_escript": helper_attr("escript"),
        "_driver": attr.label(default = "//erlang/private:erlc.escript", allow_single_file = True),
    },
    toolchains = [config_common.toolchain_type(_TOOLCHAIN, mandatory = False)],
)
