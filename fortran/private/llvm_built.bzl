"""Builds a C++ dependency with LLVM, for code cl rejects."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

visibility("public")

def _llvm_built_transition_impl(_settings, _attr):
    return {
        str(Label("//cc:compiler")): "llvm",
        str(Label("//cc:target_compiler")): "",
    }

_llvm_built_transition = transition(
    implementation = _llvm_built_transition_impl,
    inputs = [],
    outputs = [
        str(Label("//cc:compiler")),
        str(Label("//cc:target_compiler")),
    ],
)

def _llvm_built_impl(ctx):
    return [ctx.attr.dep[0][CcInfo]]

llvm_built = rule(
    implementation = _llvm_built_impl,
    doc = "Forwards the CcInfo of a dependency built with LLVM, whatever //cc:compiler says.",
    attrs = {"dep": attr.label(mandatory = True, providers = [CcInfo], cfg = _llvm_built_transition, doc = "The C++ dependency.")},
)
