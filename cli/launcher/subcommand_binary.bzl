"""Binaries that hold one dx subcommand."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//rust:defs.bzl", "rust_binary")
load("//tools/testing:subcommand_test.bzl", "subcommand_test")

visibility("//...")

_LOSSY = "map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>()"

_ARGS = {
    "lossy": "args." + _LOSSY,
    "named": "env::args_os().skip(1)." + _LOSSY,
    "os": "args.collect::<Vec<_>>()",
}

_MAIN = """\
use std::env;
use std::process;

fn exit_code(code: impl Into<i32>) -> i32 {
    code.into()
}

fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != "%{subcommand}") {
        eprintln!("%{subcommand}: the first argument must be %{subcommand}");
        process::exit(2);
    }
    process::exit(exit_code(%{entry}(&%{args})));
}
"""

def subcommand_binary(name, entry, lib, subcommand = None, args_as = "lossy", target_compatible_with = None, test_args = None, stderr = None):
    """Declares the binary that runs `entry` of the crate `lib` for `subcommand` (default `name`), and its subcommand_test. `entry` gets the arguments as Strings ("lossy"), as Strings after the subcommand ("named") or as OsStrings ("os")."""
    subcommand = subcommand or name
    main = name + "_main.rs"
    write_file(
        name = name + "_main",
        out = main,
        content = [_MAIN.replace("%{subcommand}", subcommand).replace("%{entry}", entry).replace("%{args}", _ARGS[args_as])],
        newline = "unix",
        visibility = ["//visibility:private"],
    )
    rust_binary(
        name = name,
        srcs = [main],
        crate_root = main,
        target_compatible_with = target_compatible_with,
        visibility = ["//visibility:public"],
        deps = [lib],
    )
    test = {"args": test_args, "stderr": stderr}
    subcommand_test(
        name = subcommand + "_subcommand_test",
        binary = ":" + name,
        subcommand = subcommand,
        **{key: value for key, value in test.items() if value != None}
    )
