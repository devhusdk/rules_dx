"""Tests that a WASI test builds its module for WASI preview 1 and runs it under the pinned Wasmtime."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "target_has")
load("//core:wasi_test.bzl", "dx_wasi_test_rule", "dx_wrap_wasi_test", "wasi_test_error")
load("//core:wrapper.bzl", "dx_language_spec")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

def _module_test_impl(ctx):
    module = ctx.actions.declare_file(ctx.label.name + (".wasm" if target_has(ctx, ctx.attr._wasi) else ".native"))
    ctx.actions.write(module, "", is_executable = True)
    return [DefaultInfo(executable = module)]

_module_test = rule(
    implementation = _module_test_impl,
    test = True,
    attrs = {
        "data": attr.label_list(allow_files = True),
        "srcs": attr.label_list(allow_files = True),
        "_wasi": attr.label(default = Label("@platforms//os:wasi")),
    },
)

_forward_test = dx_wasi_test_rule(
    dx_language_spec(what = "wasi_subject", quality_specs = [("text", ["txt"])], allow_files = [".txt"]),
)

def _wiring_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    package = target.label.package
    module = target.label.name + ".wasm"
    runfiles = [file.short_path for file in target[DefaultInfo].default_runfiles.files.to_list()]
    asserts.true(env, package + "/" + module in runfiles, "no {} in {}".format(module, runfiles))
    run = target[RunEnvironmentInfo]
    asserts.equals(env, "{}/{}/{}".format(ctx.workspace_name, package, module), run.environment["DX_TEST_BINARY"])
    asserts.true(env, run.environment["DX_WASI_RUNTIME"] in runfiles, "the runtime is not in the runfiles")
    asserts.equals(env, [package + "/wrapper_forward_src.txt"], json.decode(run.environment["DX_WASI_DATA"]))
    asserts.equals(env, ["DECLARED", "INHERITED", "TEST_TARGET", "TESTBRIDGE_TEST_ONLY"], json.decode(run.environment["DX_WASI_ENV"]))
    asserts.equals(env, "declared", run.environment["DECLARED"])
    asserts.equals(env, ["INHERITED"], run.inherited_environment)
    return analysistest.end(env)

_wiring_test = analysistest.make(_wiring_test_impl)

def wasi_test_tests(name):
    """Declares a WASI test over a stub module and checks what its runner gets, and which platforms lists a test takes."""
    dx_wrap_wasi_test(
        name = name + "_subject",
        upstream_rule = _module_test,
        forward_rule = _forward_test,
        srcs = [],
        testonly = True,
        data = ["wrapper_forward_src.txt"],
        env = {"DECLARED": "declared"},
        env_inherit = ["INHERITED"],
        platforms = ["wasip1_wasm32"],
        tags = ["manual"],
    )
    _wiring_test(
        name = name,
        size = "small",
        target_under_test = ":" + name + "_subject",
    )
    starlark_test(
        name = name + "_platforms",
        size = "small",
        mode = "unit",
        checks = [
            expect_equal("a WASI test", wasi_test_error(["wasip1_wasm32"]), ""),
            expect_equal("a native test", wasi_test_error(["linux_arm64", "linux_x86_64"]), ""),
            expect_equal("WASI with a host", wasi_test_error(["linux_x86_64", "wasip1"]), "write one test for wasip1 and one for the other platforms"),
            expect_equal("a browser module", wasi_test_error(["web_wasm32"]), "nothing runs a test built for web_wasm32"),
            expect_equal("a browser module with a rule for it", wasi_test_error(["web"], "browser_test"), "nothing runs a test built for web; use browser_test"),
        ],
    )
