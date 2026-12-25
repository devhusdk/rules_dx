"""The binary of a quality check that ships as a release asset of its own."""

load("//cli/launcher:subcommand_binary.bzl", "tool_binary")
load("//core/quality/exec:crate_allowlist_tests.bzl", "crate_allowlist_test")
load("//tools/testing:binary_exit_test.bzl", "binary_exit_test")

visibility("//core/quality/...")

def check_binary(name, entry, lib, crates, output, args_as = "lossy"):
    """Declares the binary that runs `entry` of the crate `lib`, a test that it links no crate of this repository outside `crates`, and a test that it exits with 2 and prints `output` for an unknown argument."""
    tool_binary(
        name = name,
        args_as = args_as,
        entry = entry,
        lib = lib,
    )
    binary_exit_test(
        name = name + "_exit_test",
        args = ["--bogus"],
        binary = ":" + name,
        exit_code = 2,
        output = output,
    )
    crate_allowlist_test(
        name = "crate_allowlist_test",
        size = "small",
        allowed = crates,
        required = crates,
        target_under_test = ":" + name,
    )
