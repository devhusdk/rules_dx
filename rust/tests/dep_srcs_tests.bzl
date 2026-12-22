"""Analysis test that a crate's compile actions read the sources of the crates whose macros it may expand."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("//rust/private/quality:rust_clippy.bzl", "dx_clippy_aspect")
load("//rust/private/quality:rust_rustc.bzl", "dx_rustc_aspect")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

_EXPECTED = ["rust/tests/fixtures/dep_srcs/inner.rs", "rust/tests/fixtures/dep_srcs/generated.rs"]

_UNREAD = ["rust/tests/fixtures/dep_srcs/outer.rs"]

def _impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "Rustc") + actions_with_mnemonic(env, "RustcMetadata")
    asserts.true(env, "Rustc" in [a.mnemonic for a in actions], "the fixture crate has no Rustc action")
    for action in actions:
        inputs = [f.short_path for f in action.inputs.to_list()]
        for path in _EXPECTED:
            asserts.true(env, path in inputs, "{} does not read {}".format(action.mnemonic, path))
        for path in _UNREAD:
            asserts.false(env, path in inputs, "{} reads {}".format(action.mnemonic, path))
    return analysistest.end(env)

_dep_srcs_inputs_test = analysistest.make(_impl)

def dep_srcs_inputs_test(name, size, **kwargs):
    """Fails when the Rustc or RustcMetadata action of the fixture crate lacks or adds a transitive dependency's sources."""
    _dep_srcs_inputs_test(name = name, target_under_test = "//rust/tests/fixtures/dep_srcs:user", size = size, **kwargs)

def _diagnostics_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.equals(env, [], [a for a in target.actions if a.mnemonic == "RustcCheck"], "RustcCheck repeats the Clippy typecheck")
    for mnemonic in ["Rustc", "Clippy"]:
        actions = [a for a in target.actions if a.mnemonic == mnemonic]
        asserts.equals(env, 1, len(actions), "want one {} action".format(mnemonic))
        for action in actions:
            inputs = [f.short_path for f in action.inputs.to_list()]
            for path in _EXPECTED:
                asserts.equals(env, mnemonic == "Rustc", path in inputs, "{} reading {}".format(mnemonic, path))
    return analysistest.end(env)

_diagnostics_dep_srcs_test = analysistest.make(_diagnostics_impl, extra_target_under_test_aspects = [dx_clippy_aspect, dx_rustc_aspect])

def diagnostics_dep_srcs_test(name, size, **kwargs):
    """Fails when the fixture test's Clippy action reads a transitive dependency's sources or a RustcCheck repeats it."""
    _diagnostics_dep_srcs_test(name = name, target_under_test = "//rust/tests/fixtures/dep_srcs:user_test", size = size, **kwargs)

def _rustc_check_impl(ctx):
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    for mnemonic in ["Rustc", "RustcCheck"]:
        matching = [a for a in actions if a.mnemonic == mnemonic]
        asserts.equals(env, 1, len(matching), "want one {} action".format(mnemonic))
        for action in matching:
            inputs = [f.short_path for f in action.inputs.to_list()]
            for path in _EXPECTED:
                asserts.equals(env, mnemonic == "Rustc", path in inputs, "{} reading {}".format(mnemonic, path))
    return analysistest.end(env)

_rustc_check_dep_srcs_test = analysistest.make(_rustc_check_impl, extra_target_under_test_aspects = [dx_rustc_aspect])

def rustc_check_dep_srcs_test(name, size, **kwargs):
    """Fails when the fixture test's RustcCheck action, run without Clippy, reads a transitive dependency's sources."""
    _rustc_check_dep_srcs_test(name = name, target_under_test = "//rust/tests/fixtures/dep_srcs:user_test_no_clippy", size = size, **kwargs)

def _exports_macros_impl(ctx):
    env = analysistest.begin(ctx)
    crate_info = analysistest.target_under_test(env)[rust_common.crate_info]
    asserts.equals(env, ctx.attr.exports_macros, crate_info.exports_macros, "{} exports_macros".format(crate_info.name))
    return analysistest.end(env)

_crate_exports_macros_test = analysistest.make(_exports_macros_impl, attrs = {"exports_macros": attr.bool(mandatory = True)})

def crate_exports_macros_test(name, size, target_under_test, exports_macros, **kwargs):
    """Fails when a crate repository's macro scan disagrees with the crate's `#[macro_export]` macros."""
    _crate_exports_macros_test(name = name, target_under_test = target_under_test, exports_macros = exports_macros, size = size, **kwargs)
