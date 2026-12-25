"""Rules of a .bzl file that no registry of quality carriers lists, for the tests of the guard aspect."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core/quality:sources.bzl", "quality_sources_info")

visibility(["//core/quality"])

def _unregistered_subject_impl(ctx):
    if ctx.attr.carries == "sources":
        return [quality_sources_info({"rust": ctx.files.srcs}, str(ctx.label))]
    if ctx.attr.carries == "compile_action":
        out = ctx.actions.declare_file(ctx.label.name + ".out")
        ctx.actions.run_shell(outputs = [out], command = ": > " + out.path, mnemonic = ctx.attr.mnemonic)
        return [DefaultInfo(files = depset([out]))]
    return [CcInfo()] if ctx.attr.carries == "cc_info" else []

unregistered_subject = rule(
    implementation = _unregistered_subject_impl,
    attrs = {
        "carries": attr.string(doc = "How the target shows its sources to the quality aspects.", values = ["cc_info", "compile_action", "nothing", "sources"]),
        "mnemonic": attr.string(doc = "The mnemonic of the compile action, when the target carries one."),
        "srcs": attr.label_list(allow_files = True, doc = "The sources the target owns."),
    },
    doc = "Shows sources or compile actions to the quality aspects in one of several ways.",
)

def _elixir_bytecode_impl(_ctx):
    return []

elixir_bytecode = rule(
    implementation = _elixir_bytecode_impl,
    doc = "Has the name of a kind that a helper aspect replays.",
)
