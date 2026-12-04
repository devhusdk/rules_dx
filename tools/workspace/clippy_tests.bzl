"""Analysis tests for the clippy config dx binds in .dx/bazelrc."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

_CLIPPY_TOML = str(Label("@rules_rust//rust/settings:clippy.toml"))

def _bound_file_impl(ctx):
    env = analysistest.begin(ctx)
    files = analysistest.target_under_test(env)[DefaultInfo].files.to_list()
    asserts.equals(env, [ctx.attr.expected], [str(f.owner) for f in files])
    return analysistest.end(env)

_bound_file_test = analysistest.make(
    _bound_file_impl,
    attrs = {"expected": attr.string()},
)

_bound_dx_export_test = analysistest.make(
    _bound_file_impl,
    attrs = {"expected": attr.string()},
    config_settings = {_CLIPPY_TOML: str(Label("//:typos.toml"))},
)

def clippy_config_tests(name):
    """Checks the clippy setting reads the root clippy.toml, and can read a file exported only to //.dx.

    Args:
      name: name of the test suite.
    """
    native.filegroup(
        name = name + "_setting",
        testonly = True,
        srcs = ["//config:clippy_toml"],
    )
    _bound_file_test(
        name = name + "_root",
        size = "small",
        target_under_test = name + "_setting",
        expected = str(Label("//:clippy.toml")),
    )
    _bound_dx_export_test(
        name = name + "_dx_export",
        size = "small",
        target_under_test = name + "_setting",
        expected = str(Label("//:typos.toml")),
    )
    native.test_suite(
        name = name,
        tests = [name + "_root", name + "_dx_export"],
    )
