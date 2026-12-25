"""Diagnostics test macros."""

load("//rust:defs.bzl", "rust_test")

visibility(["//cc/...", "//java/...", "//javascript/...", "//kotlin/..."])

_JVM_LANGUAGES = ["java", "kotlin"]
_JVM_TOOL_BATCH = Label("//java/tests:tool_batch")

def dx_diagnostics_test(name, language, data, env, **kwargs):
    rust_test(
        name = name,
        crate = Label("//tools/testing:%s_diagnostics_test_crate" % language),
        data = data + ([_JVM_TOOL_BATCH] if language in _JVM_LANGUAGES else []),
        env = env | ({"DX_JVM_TOOL_BATCH": "$(rootpath %s)" % _JVM_TOOL_BATCH} if language in _JVM_LANGUAGES else {}),
        deps = [Label("//tools/testing:dx_testing")],
        **kwargs,
    )
