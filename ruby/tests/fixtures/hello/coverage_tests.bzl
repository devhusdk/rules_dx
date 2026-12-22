"""Analysis tests that Ruby targets report their sources and their deps' sources as instrumented files."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_dx//core/testing:defs.bzl", "target_test")

visibility("private")

def _instrumented_impl(env, target):
    files = [f.short_path for f in target[InstrumentedFilesInfo].instrumented_files.to_list()]
    asserts.equals(env, sorted(env.ctx.attr.expect), sorted(files))

instrumented_files_test = target_test(
    _instrumented_impl,
    attrs = {"expect": attr.string_list(doc = "Expected instrumented source short paths.")},
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrument_test_targets": True,
        "//command_line_option:instrumentation_filter": "^//",
    },
)
