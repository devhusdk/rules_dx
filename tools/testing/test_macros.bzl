"""Diagnostics test macros."""

load("//rust:defs.bzl", "rust_test")

visibility(["//cc/...", "//java/...", "//javascript/...", "//kotlin/..."])

def dx_diagnostics_test(name, language, data, env, **kwargs):
    rust_test(
        name = name,
        crate = Label("//tools/testing:%s_diagnostics_test_crate" % language),
        data = data,
        env = env,
        deps = [Label("//tools/testing:dx_testing")] + ([Label("//cli/test_scratch:dx_test_scratch")] if language == "java" else []),
        **kwargs,
    )
