"""Tests of the dx rustc typecheck aspect."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:msvc_crt.bzl", "MSVC_STATIC_CRT_CONFIG")
load("//rust/private/quality:rust_rustc.bzl", "DxRustcInfo", "dx_rustc_aspect")

visibility(["//rust/tests/fixtures/native_call"])

def _rustc_check_linker_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    actions = target.actions
    diagnostics = target[DxRustcInfo].diagnostics
    check = [a for a in actions if [f for f in a.outputs.to_list() if f in diagnostics]]
    asserts.equals(env, ["Clippy"], [a.mnemonic for a in check], "want the Clippy action to write the rustc diagnostics")
    native = ctx.attr.native.label
    linked = [f for a in actions if a.mnemonic == "Rustc" for f in a.inputs.to_list() if f.owner == native]
    asserts.true(env, len(linked) > 0, "the Rustc action links no output of %s" % native)
    if len(check) == 1:
        staged = [f.path for f in check[0].inputs.to_list() if f.owner == native]
        asserts.equals(env, [], staged, "the diagnostics action stages linker inputs of %s" % native)
    return analysistest.end(env)

rustc_check_linker_inputs_test = analysistest.make(
    _rustc_check_linker_inputs_test_impl,
    attrs = {"native": attr.label(doc = "A native library the crate under test links.")},
    config_settings = MSVC_STATIC_CRT_CONFIG,
    extra_target_under_test_aspects = [dx_rustc_aspect],
)
