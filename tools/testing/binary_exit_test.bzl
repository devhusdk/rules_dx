"""Tests that a binary turns a command line into an exit code and a message."""

load("//rust:defs.bzl", "rust_test")

visibility(["//cli/...", "//core/...", "//deploy/..."])

def binary_exit_test(name, binary, args, exit_code, output, **kwargs):
    """Runs `binary` with `args` and checks that it exits with `exit_code` and that its stdout or stderr names `output`."""
    rust_test(
        name = name,
        size = "small",
        crate = Label("//tools/testing:binary_exit_test_crate"),
        crate_name = "binary_exit_test",
        data = [binary],
        env = {
            "DX_BINARY": "$(rootpath " + binary + ")",
            "DX_BINARY_ARGS": "\n".join(args),
            "DX_BINARY_EXIT_CODE": str(exit_code),
            "DX_BINARY_OUTPUT": output,
        },
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
        ],
        **kwargs,
    )
