"""Tests the command line of a binary that holds one dx subcommand."""

load("//rust:defs.bzl", "rust_test")

visibility(["//..."])

_UNKNOWN_FLAG = "--dx-unknown-flag"

def subcommand_test(name, binary, subcommand, args = [_UNKNOWN_FLAG], stderr = _UNKNOWN_FLAG, **kwargs):
    """Checks that `binary` refuses another subcommand, and that `subcommand` gets `args`, rejects them and names `stderr`."""
    rust_test(
        name = name,
        size = "small",
        crate = Label("//tools/testing:subcommand_test_crate"),
        crate_name = "subcommand_test",
        data = [binary],
        env = {
            "DX_SUBCOMMAND": subcommand,
            "DX_SUBCOMMAND_ARGS": "\n".join(args),
            "DX_SUBCOMMAND_BINARY": "$(rootpath " + binary + ")",
            "DX_SUBCOMMAND_STDERR": stderr,
        },
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
        ],
        **kwargs,
    )
