"""Analysis test that a Go program with a cc_library dependency never asks Windows to link that library's DLL."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    runfiles = analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files.to_list()
    asserts.equals(env, [], [f.basename for f in runfiles if f.extension == "dll"])
    return analysistest.end(env)

_windows_cdep_runfiles_test = analysistest.make(
    _impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64"))},
)

def windows_cdep_runfiles_test(name, target_under_test):
    """Asserts the Windows build of the target under test carries no DLL."""
    _windows_cdep_runfiles_test(name = name, size = "small", target_under_test = target_under_test)
