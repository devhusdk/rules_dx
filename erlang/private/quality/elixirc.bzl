"""Replays the elixirc compilation of a target and records the compiler warnings."""

load("//core:resources.bzl", "dx_medium_resources")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//elixir/private:compile.bzl", "ElixirCompileInfo", "elixirc_arguments")
load("//erlang/private/quality:erlc.bzl", "merged_logs")

visibility(["//erlang/..."])

_ELIXIRC_KINDS = ["elixir_bytecode"]

_TOOLCHAIN = Label("//erlang:exec_toolchain_type")

ElixircInfo = provider(
    doc = "elixirc output from compiling the sources of one elixir_bytecode target.",
    fields = {
        "logs": "list of File: elixirc output per elixir_bytecode target.",
        "names": "list of string: the target name per entry.",
        "statuses": "list of File: elixirc exit code per entry.",
    },
)

def _targets(attrs, name):
    value = getattr(attrs, name, None)
    if value == None:
        return []
    return value if type(value) == "list" else [value]

def _elixirc_impl(target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind not in _ELIXIRC_KINDS:
        infos = [t[ElixircInfo] for name in ["upstream", "beam"] for t in _targets(attrs, name) if ElixircInfo in t]
        return merged_logs(ElixircInfo, infos)

    if ctx.toolchains[_TOOLCHAIN] == None:
        return []

    name = target.label.name
    erl_libs = target[ElixirCompileInfo].erl_libs
    log = ctx.actions.declare_file("dx_elixirc/%s/%s.log" % (name, name))
    status = ctx.actions.declare_file("dx_elixirc/%s/%s.exit" % (name, name))
    args = ctx.actions.args()
    args.add("check")
    args.add(log)
    args.add(status)
    elixirc_arguments(args, target.label, erl_libs, ctx.rule.files.erlang, [opt for opt in attrs.elixirc_opts if opt != "--warnings-as-errors"], ctx.rule.files.srcs, target[ElixirCompileInfo].config, attrs.no_warn_undefined, ctx.rule.files.mix_exs)
    ctx.actions.run(
        mnemonic = "ElixircWarnings",
        progress_message = "elixirc diagnostics %{label}",
        executable = helper_target(ctx.attr._driver)[DefaultInfo].files_to_run,
        arguments = [args],
        inputs = depset(ctx.rule.files.srcs + ctx.rule.files.erlang + ctx.rule.files.data + ctx.rule.files.mix_exs + target[ElixirCompileInfo].config_files, transitive = [erl_libs.files]),
        outputs = [log, status],
        execution_requirements = {"supports-path-mapping": ""},
        resource_set = dx_medium_resources,
        toolchain = _TOOLCHAIN,
    )
    return [ElixircInfo(logs = [log], names = [name], statuses = [status])]

elixirc_aspect = aspect(
    implementation = _elixirc_impl,
    doc = "Replays the elixirc compilation of a target and records the compiler warnings.",
    attr_aspects = ["upstream", "beam"],
    propagation_predicate = language_helper_admits("beam"),
    attrs = {
        "_driver": helper_attr("elixir_driver"),
    },
    toolchains = [config_common.toolchain_type(_TOOLCHAIN, mandatory = False)],
)
