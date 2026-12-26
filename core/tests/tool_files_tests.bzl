"""Analysis test for tool_files."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:tool_files.bzl", "tool_files")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _tool_last_check(env, target):
    asserts.equals(
        env,
        ["answer_fixture.txt", "shape_fixture.txt", "native_test_fixture.sh"],
        [file.basename for file in target[DefaultInfo].files.to_list()],
    )

_tool_last_test = target_test(_tool_last_check)

def tool_files_tests(name):
    """Declares the test that a tool is listed once, after the files it needs."""
    tool_files(
        name = name + "_subject",
        testonly = True,
        files = ["answer_fixture.txt", "native_test_fixture.sh", "shape_fixture.txt"],
        tags = ["manual"],
        tool = "native_test_fixture.sh",
    )
    _tool_last_test(
        name = name + "_tool_last_test",
        size = "small",
        target_under_test = ":" + name + "_subject",
    )
