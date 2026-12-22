"""Tests that compare each tool's pins with what its upstream serves."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core:quality_pins_data.bzl", "quality_data")
load("//python:defs.bzl", "python_test")

visibility(["//core/quality/artifacts/..."])

_CHECKED_TOGETHER = ["hadolint", "shellcheck"]

def pins_slice(data, tool):
    """Returns the content of pins.json and lock.json that the upstream test of tool reads, by file name.

    Args:
      data: what quality_data() returns.
      tool: the tool's name.
    """
    tools = _CHECKED_TOGETHER if tool in _CHECKED_TOGETHER else [tool]
    pins = data["dx_quality_pins"]["tools"]
    lock = data["dx_quality_tools"]
    return {
        "lock.json": json.encode({name: lock[name] for name in tools}),
        "pins.json": json.encode({"tools": {name: pins[name] for name in tools}}),
    }

def pins_upstream_tests(name):
    """Declares one upstream test per tool, which a change to another tool's pins leaves cached.

    Args:
      name: the test_suite of all of them, and the prefix of each one's name.
    """
    data = quality_data()
    tests = []
    for tool in data["dx_quality_pins"]["tools"]:
        test = "%s_%s" % (name, tool)
        directory = "upstream/" + tool
        files = []
        for file, content in pins_slice(data, tool).items():
            out = "%s/%s" % (directory, file)
            write_file(
                name = "%s_%s" % (test, file.removesuffix(".json")),
                out = out,
                content = [content, ""],
                newline = "unix",
                visibility = ["//visibility:private"],
            )
            files.append(out)
        python_test(
            name = test,
            size = "medium",
            srcs = ["update.py"],
            args = ["--verify-only", "--tool", tool],
            data = files,
            env = {"DX_ARTIFACTS_DIR": "%s/%s" % (native.package_name(), directory)},
            main = "update.py",
            runner = "plain",
            tags = ["requires-network"],
        )
        tests.append(test)
    native.test_suite(name = name, tests = tests)
