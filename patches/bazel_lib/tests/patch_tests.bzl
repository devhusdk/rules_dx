"""Tests that Bazel watches every patch file a repository rule applies with bazel_lib."""

load("@bazel_lib//lib:repo_utils.bzl", "patch")
load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")

visibility("private")

_PATCHES = [Label("//patches/bazel_lib:first.patch"), Label("//patches/bazel_lib:second.patch")]

def _watched_by_patch(**kwargs):
    watched = []

    def watch(*files):
        watched.extend(files)

    def read(file, watch = "auto"):
        if watch != "no":
            watched.append(file)
        return ""

    def apply(file, _strip = 0, watch_patch = "auto"):
        if watch_patch != "no":
            watched.append(file)

    patch(
        struct(
            attr = struct(),
            delete = lambda _path: True,
            execute = lambda _arguments, working_directory = "": struct(return_code = 0, stderr = "", stdout = ""),
            os = struct(environ = {}, name = "linux"),
            patch = apply,
            path = str,
            read = read,
            report_progress = lambda _status: None,
            watch = watch,
        ),
        patches = _PATCHES,
        **kwargs,
    )
    return watched

def _edited_patch_refetches_test_impl(ctx):
    env = unittest.begin(ctx)
    for name, kwargs in {
        "in a directory": {"patch_directory": "package"},
        "in the repository": {},
        "with a patch tool": {"patch_tool": "patch"},
        "with patch arguments": {"patch_args": ["--binary"]},
    }.items():
        asserts.equals(env, _PATCHES, _watched_by_patch(**kwargs), name)
    return unittest.end(env)

edited_patch_refetches_test = unittest.make(_edited_patch_refetches_test_impl)
