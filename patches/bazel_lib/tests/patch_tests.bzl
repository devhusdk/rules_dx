"""Tests of how a repository rule applies patch files with bazel_lib."""

load("@bazel_lib//lib:repo_utils.bzl", "patch")
load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")

visibility("private")

_PATCHES = [Label("//patches/bazel_lib:first.patch"), Label("//patches/bazel_lib:second.patch")]

def _run_patch(**kwargs):
    """Calls `patch` and returns the patch files Bazel watches, the ones it applies itself and the commands run."""
    watched = []
    applied = []
    commands = []

    def watch(*files):
        watched.extend(files)

    def read(file, watch = "auto"):
        if watch != "no":
            watched.append(file)
        return ""

    def apply(file, strip = 0, directory = "", watch_patch = "auto"):
        applied.append((file, strip, directory))
        if watch_patch != "no":
            watched.append(file)

    def execute(arguments, working_directory = ""):
        commands.append((arguments, working_directory))
        return struct(return_code = 0, stderr = "", stdout = "")

    patch(
        struct(
            attr = struct(),
            delete = lambda _path: True,
            execute = execute,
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
    return struct(applied = applied, commands = commands, watched = watched)

def _edited_patch_refetches_test_impl(ctx):
    env = unittest.begin(ctx)
    for name, kwargs in {
        "in a directory": {"patch_directory": "package"},
        "in a directory with patch arguments": {"patch_args": ["--binary"], "patch_directory": "package"},
        "in the repository": {},
        "with a patch tool": {"patch_tool": "patch"},
        "with patch arguments": {"patch_args": ["--binary"]},
    }.items():
        asserts.equals(env, _PATCHES, _run_patch(**kwargs).watched, name)
    return unittest.end(env)

edited_patch_refetches_test = unittest.make(_edited_patch_refetches_test_impl)

def _strip_only_patch_needs_no_shell_test_impl(ctx):
    env = unittest.begin(ctx)
    for name, (kwargs, strip, directory) in {
        "in a directory": ({"patch_args": ["-p1"], "patch_directory": "package"}, 1, "package"),
        "in a directory without arguments": ({"patch_directory": "package"}, 0, "package"),
        "in the repository": ({"patch_args": ["-p1"]}, 1, ""),
    }.items():
        run = _run_patch(**kwargs)
        asserts.equals(env, [(file, strip, directory) for file in _PATCHES], run.applied, name)
        asserts.equals(env, [], run.commands, name)
    return unittest.end(env)

strip_only_patch_needs_no_shell_test = unittest.make(_strip_only_patch_needs_no_shell_test_impl)
