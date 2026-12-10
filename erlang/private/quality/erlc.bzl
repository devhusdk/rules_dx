"""Replays the erlc compilation of a target and records the compiler warnings."""

load("//core:resources.bzl", "dx_medium_resources")
load("//core/quality:sources.bzl", "helper_admits")
load("//erlang/private:compile.bzl", "ErlcInputsInfo", "erlc_arguments")

visibility(["//erlang/..."])

_TOOLCHAIN = Label("//erlang:exec_toolchain_type")

ErlcInfo = provider(
    doc = "erlc output from compiling the sources of one erlang_bytecode target.",
    fields = {
        "logs": "list of File: erlc output per erlang_bytecode target.",
        "names": "list of string: the target name per entry.",
        "statuses": "list of File: erlc exit code per entry.",
    },
)

def _replay(ctx, bytecode):
    info = bytecode[ErlcInputsInfo]
    name = bytecode.label.name
    log = ctx.actions.declare_file("dx_erlc/%s/%s.log" % (name, name))
    status = ctx.actions.declare_file("dx_erlc/%s/%s.exit" % (name, name))
    out_tree = ctx.actions.declare_directory("dx_erlc/%s/out" % name)
    escript = ctx.attr._escript[DefaultInfo].files_to_run
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    args.add(log, format = "--log=%s")
    args.add(status, format = "--status=%s")
    args.add(out_tree.path, format = "--out=%s")
    erlc_arguments(args, info, [opt for opt in info.opts if opt not in ["+warnings_as_errors", "-Werror"]])
    ctx.actions.run(
        mnemonic = "ErlcWarnings",
        progress_message = "erlc diagnostics %{label}",
        executable = escript,
        arguments = [args],
        tools = [escript],
        inputs = depset([ctx.file._driver] + info.srcs + info.hdrs + info.beam + info.staged),
        outputs = [log, status, out_tree],
        resource_set = dx_medium_resources,
        toolchain = _TOOLCHAIN,
    )
    return ErlcInfo(logs = [log], names = [name], statuses = [status])

def _erlc_impl(_target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind == "_erlang_app_info":
        if ctx.toolchains[_TOOLCHAIN] == None:
            return []
        infos = [_replay(ctx, beam) for beam in attrs.beam if ErlcInputsInfo in beam]
    else:
        upstream = getattr(attrs, "upstream", None)
        targets = upstream if type(upstream) == "list" else [upstream] if upstream != None else []
        infos = [t[ErlcInfo] for t in targets if ErlcInfo in t]
    if len(infos) == 0:
        return []
    return [ErlcInfo(
        logs = [log for info in infos for log in info.logs],
        names = [name for info in infos for name in info.names],
        statuses = [status for info in infos for status in info.statuses],
    )]

erlc_aspect = aspect(
    implementation = _erlc_impl,
    doc = "Replays the erlc compilation of a target and records the compiler warnings.",
    attr_aspects = ["upstream"],
    propagation_predicate = helper_admits,
    attrs = {
        "_escript": attr.label(default = "//erlang/private/tools:escript_or_stub", cfg = "exec", executable = True),
        "_driver": attr.label(default = "//erlang/private:erlc.escript", allow_single_file = True),
    },
    toolchains = [config_common.toolchain_type(_TOOLCHAIN, mandatory = False)],
)
