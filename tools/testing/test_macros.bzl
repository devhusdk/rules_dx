"""Format test macros."""

load("//rust:defs.bzl", "rust_test")

visibility(["//cc/...", "//cuda/...", "//java/...", "//javascript/...", "//kotlin/..."])

def dx_format_test(name, tool, srcs, args, config = None, config_data = [], env = {}, **kwargs):
    """Runs a formatter as a test; in args, {srcs} is all of srcs in one run and {src} is one file per run. The tool sees copies of srcs, config and config_data and no other file."""
    env = dict(env)
    env["DX_FORMAT_TOOL"] = "$(rootpath %s)" % tool
    env["DX_FORMAT_ARGS"] = " ".join(args)
    env["DX_FORMAT_SRCS"] = " ".join(["$(rootpaths %s)" % src for src in srcs])
    extra = [tool] + srcs
    if config:
        env["DX_FORMAT_CONFIG"] = "$(rootpath %s)" % config
        env["DX_FORMAT_CONFIG_DATA"] = " ".join(["$(rootpaths %s)" % file for file in config_data])
        extra += [config] + config_data
    rust_test(
        name = name,
        crate = Label("//tools/testing:format_test_crate"),
        data = extra,
        env = env,
        deps = [Label("//tools/testing:dx_testing")],
        **kwargs,
    )

def dx_diagnostics_test(name, language, data, env, **kwargs):
    rust_test(
        name = name,
        crate = Label("//tools/testing:%s_diagnostics_test_crate" % language),
        data = data,
        env = env,
        deps = [Label("//tools/testing:dx_testing")] + ([Label("//cli/test_scratch:dx_test_scratch")] if language == "java" else []),
        **kwargs,
    )

CLANG_FORMAT_ARGS = ["--dry-run", "--Werror", "--style=file:{config}", "{srcs}"]
