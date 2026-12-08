"""Analysis test for analysis_srcs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load(":analysis_srcs.bzl", "analysis_srcs")

def _placeholders_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[DefaultInfo]
    asserts.equals(env, ["tools/testing/Cargo.toml", "tools/testing/analysis_srcs.bzl"], sorted([file.short_path for file in info.files.to_list()]))
    links = sorted([(link.path, link.target_file.basename) for link in info.default_runfiles.symlinks.to_list()])
    asserts.equals(env, [("tools/testing/src/lib.rs", "analysis_srcs_test_srcs.placeholder")], links)
    return analysistest.end(env)

_placeholders_test = analysistest.make(_placeholders_impl)

def analysis_srcs_tests(name):
    """Instantiates the analysis_srcs analysis test."""
    analysis_srcs(name = name + "_srcs", testonly = True, srcs = ["Cargo.toml", "analysis_srcs.bzl", "src/lib.rs"], tags = ["manual"])
    _placeholders_test(name = name, target_under_test = ":" + name + "_srcs", size = "small")
