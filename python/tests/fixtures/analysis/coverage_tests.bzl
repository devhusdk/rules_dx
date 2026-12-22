"""Analysis test that python sources are instrumented under coverage."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _instrumented_impl(env, target):
    names = [f.basename for f in target[InstrumentedFilesInfo].instrumented_files.to_list()]
    asserts.true(env, "catalog.py" in names, "catalog.py not instrumented: %s" % names)

instrumented_sources_test = target_test(
    _instrumented_impl,
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrumentation_filter": "python/tests/fixtures/python_service",
    },
)
