"""Unit tests of the elixirc replay command."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//erlang/private/quality:elixirc.bzl", "elixirc_command")

visibility("private")

def _command():
    return elixirc_command(
        env_program = "bazel-out/coreutils_bin/env",
        elixir_home = "bazel-out/elixir",
        erlang_root = "bazel-out/erlang",
        coreutils_path = "bazel-out/coreutils_bin",
        erl_libs_path = "",
        out = "out",
        elixirc_opts = [],
        srcs = ["a.ex"],
    )

def elixirc_script_test_suite(name, size):
    """Declares the elixirc replay command unit test."""
    command = _command()
    starlark_test(
        name = name,
        mode = "unit",
        size = size,
        checks = [
            expect_equal(
                "elixirc command sets a host PATH",
                [arg for arg in command if arg.startswith("PATH=")],
                ["PATH=__BAZEL_EXECUTION_ROOT__/bazel-out/elixir/bin:__BAZEL_EXECUTION_ROOT__/bazel-out/erlang/bin:__BAZEL_EXECUTION_ROOT__/bazel-out/coreutils_bin"],
            ),
            expect_equal(
                "elixirc command ends with the elixirc invocation",
                command[-4:],
                ["__BAZEL_EXECUTION_ROOT__/bazel-out/elixir/bin/elixirc", "-o", "out", "a.ex"],
            ),
        ],
    )
