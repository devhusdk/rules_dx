"""Analysis test that a crate's compile actions read the sources of the crates whose macros it may expand."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//rust/private/quality:rust_clippy.bzl", "dx_clippy_aspect")
load("//rust/private/quality:rust_rustc.bzl", "dx_rustc_aspect")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

_EXPECTED = ["rust/tests/fixtures/dep_srcs/inner.rs", "rust/tests/fixtures/dep_srcs/outer.rs"]

def _impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "Rustc") + actions_with_mnemonic(env, "RustcMetadata")
    asserts.equals(env, ["Rustc", "RustcMetadata"], sorted([a.mnemonic for a in actions]))
    for action in actions:
        inputs = [f.short_path for f in action.inputs.to_list()]
        for path in _EXPECTED:
            asserts.true(env, path in inputs, "{} does not read {}".format(action.mnemonic, path))
    return analysistest.end(env)

_dep_srcs_inputs_test = analysistest.make(_impl)

def dep_srcs_inputs_test(name, size, **kwargs):
    """Fails when the Rustc or RustcMetadata action of the fixture crate lacks a transitive dependency's sources."""
    _dep_srcs_inputs_test(name = name, target_under_test = "//rust/tests/fixtures/dep_srcs:user", size = size, **kwargs)

def _diagnostics_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    for mnemonic in ["Rustc", "Clippy", "RustcCheck"]:
        actions = [a for a in target.actions if a.mnemonic == mnemonic]
        asserts.equals(env, 1, len(actions), "want one {} action".format(mnemonic))
        for action in actions:
            inputs = [f.short_path for f in action.inputs.to_list()]
            for path in _EXPECTED:
                asserts.equals(env, mnemonic == "Rustc", path in inputs, "{} reading {}".format(mnemonic, path))
    return analysistest.end(env)

_diagnostics_dep_srcs_test = analysistest.make(_diagnostics_impl, extra_target_under_test_aspects = [dx_clippy_aspect, dx_rustc_aspect])

def diagnostics_dep_srcs_test(name, size, **kwargs):
    """Fails when the Clippy or RustcCheck action of the fixture test reads a transitive dependency's sources."""
    _diagnostics_dep_srcs_test(name = name, target_under_test = "//rust/tests/fixtures/dep_srcs:user_test", size = size, **kwargs)
