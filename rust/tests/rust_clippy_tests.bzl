"""Tests of the dx clippy aspect."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:msvc_crt.bzl", "MSVC_STATIC_CRT_CONFIG")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//rust/private/quality:rust_clippy.bzl", "ALLOW_UNSAFE_CODE", "DxClippyInfo", "dx_clippy_aspect", "test_crate_flags")

def _clippy_out_dir_test_impl(env, target):
    actions = target.actions
    clippy = [a for a in actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    crate_dirs = [f.dirname for a in actions if a.mnemonic in ["Rustc", "RustcMetadata"] for f in a.outputs.to_list()]
    asserts.true(env, len(crate_dirs) > 0, "no Rustc or RustcMetadata outputs")
    if len(clippy) == 1:
        out_dirs = [arg[len("--out-dir="):] for arg in clippy[0].argv if arg.startswith("--out-dir=")]
        asserts.equals(env, 1, len(out_dirs), "want one --out-dir: %s" % clippy[0].argv)
        if len(out_dirs) == 1:
            asserts.false(env, out_dirs[0] in crate_dirs, "Clippy writes its .rmeta beside the crate outputs in " + out_dirs[0])

clippy_out_dir_test = target_test(
    _clippy_out_dir_test_impl,
    config_settings = {
        str(Label("@rules_rust//rust/settings:pipelined_compilation")): True,
    },
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _clippy_unsafe_code_test_impl(ctx):
    env = analysistest.begin(ctx)
    clippy = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    if len(clippy) == 1:
        asserts.equals(env, ctx.attr.allowed, ALLOW_UNSAFE_CODE in clippy[0].argv, "%s in %s" % (ALLOW_UNSAFE_CODE, clippy[0].argv))
    return analysistest.end(env)

clippy_unsafe_code_test = analysistest.make(
    _clippy_unsafe_code_test_impl,
    attrs = {"allowed": attr.bool(doc = "Whether the crate under test sets allow_unsafe_code.")},
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _clippy_diagnostics_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.run_shell(
        inputs = ctx.attr.dep[DxClippyInfo].diagnostics,
        outputs = [out],
        command = "sed 's/-ST-[0-9a-f]*//g' \"$1\" > \"$2\"",
        arguments = [ctx.attr.dep[DxClippyInfo].diagnostics[0].path, out.path],
        mnemonic = "ClippyDiagnostics",
    )
    return [DefaultInfo(files = depset([out]))]

clippy_diagnostics = rule(
    implementation = _clippy_diagnostics_impl,
    doc = "Exposes the dx clippy diagnostics of dep without the configuration hash in its paths.",
    attrs = {"dep": attr.label(aspects = [dx_clippy_aspect], mandatory = True)},
)

def rust_clippy_test_suite(name, size = "small"):
    """Declares the unit tests of the clippy test crate flags."""
    kept = ["-Dclippy::todo", "-Dunsafe_op_in_unsafe_fn", "-Dunused_must_use", "-Dwarnings", "--cap-lints=warn"]
    starlark_test(
        name = name,
        mode = "unit",
        size = size,
        checks = [
            expect_equal(
                "test crates drop the exempt lints",
                test_crate_flags([
                    "-Dclippy::unwrap_used",
                    "--deny=clippy::expect_used",
                    "-Wclippy::panic",
                    "--force-warn=clippy::unwrap-in-result",
                    "-Fclippy::indexing_slicing",
                ]),
                [],
            ),
            expect_equal("test crates keep the other lints", test_crate_flags(kept), kept),
        ],
    )

def _clippy_linker_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    clippy = [a for a in actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    native = ctx.attr.native.label
    linked = [f for a in actions if a.mnemonic == "Rustc" for f in a.inputs.to_list() if f.owner == native]
    asserts.true(env, len(linked) > 0, "the Rustc action links no output of %s" % native)
    if len(clippy) == 1:
        staged = [f.path for f in clippy[0].inputs.to_list() if f.owner == native]
        asserts.equals(env, [], staged, "Clippy stages linker inputs of %s" % native)
    return analysistest.end(env)

clippy_linker_inputs_test = analysistest.make(
    _clippy_linker_inputs_test_impl,
    attrs = {"native": attr.label(doc = "A native library the crate under test links.")},
    config_settings = MSVC_STATIC_CRT_CONFIG,
    extra_target_under_test_aspects = [dx_clippy_aspect],
)
