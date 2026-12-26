"""Analysis tests for the unstable features that a rust_test may use."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//rust:defs.bzl", "rust_test")

visibility(["//rust/tests/fixtures/empty"])

_NO_FEATURES = "-Zallow-features="

def _check(env, actions):
    rustc = [action for action in actions if action.mnemonic == "Rustc"]
    asserts.equals(env, 1, len(rustc), "Rustc actions")
    for action in rustc:
        asserts.equals(env, env.ctx.attr.bootstrap, action.env.get("RUSTC_BOOTSTRAP", ""), "RUSTC_BOOTSTRAP")
        asserts.equals(env, env.ctx.attr.blocked, _NO_FEATURES in action.argv, _NO_FEATURES)

_ATTRS = {
    "blocked": attr.bool(doc = "Whether rustc refuses every unstable feature."),
    "bootstrap": attr.string(doc = "The RUSTC_BOOTSTRAP of the compile."),
}

_unstable_features_test = platform_actions_test(_check, attrs = _ATTRS)

_other_crate_test = platform_actions_test(
    _check,
    attrs = _ATTRS,
    config_settings = {"//command_line_option:action_env": ["RUSTC_BOOTSTRAP=other"]},
)

def unstable_features_tests(name, src, size = "small"):
    """Checks that the test harness turns on no unstable feature, and takes none away from a crate with its own RUSTC_BOOTSTRAP, also when the build sets RUSTC_BOOTSTRAP for another crate."""
    rust_test(name = name + "_subject_test", size = size, srcs = [src], crate_root = src, tags = ["manual"])
    rust_test(name = name + "_own_subject_test", size = size, srcs = [src], crate_root = src, rustc_env = {"RUSTC_BOOTSTRAP": "1"}, tags = ["manual"])
    _unstable_features_test(name = name + "_blocked", size = size, blocked = True, bootstrap = name + "_subject_test", target_under_test = ":" + name + "_subject_test_upstream")
    _unstable_features_test(name = name + "_own", size = size, bootstrap = "1", target_under_test = ":" + name + "_own_subject_test_upstream")
    _other_crate_test(name = name + "_other_crate", size = size, blocked = True, bootstrap = name + "_subject_test", target_under_test = ":" + name + "_subject_test_upstream")
