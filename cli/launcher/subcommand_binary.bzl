"""Binaries that hold one dx subcommand or one tool."""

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

_BY_ARGV0 = """\
    if let Some(status) = %{argv0_entry}(env::args_os()) {
        process::exit(status);
    }
"""

_TOOL_MAIN = """\
use std::env;
use std::process;

fn main() {
    let args = env::args_os().skip(1);
    process::exit(%{entry}(&%{args}));
}
"""

_MAIN = """\
use std::env;
use std::process;

fn exit_code(code: impl Into<i32>) -> i32 {
    code.into()
}

fn main() {
%{by_argv0}    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != "%{subcommand}") {
        eprintln!("%{subcommand}: the first argument must be %{subcommand}");
        process::exit(2);
    }
    process::exit(exit_code(%{entry}(&%{args})));
}
"""

def _main_binary(name, content, lib, target_compatible_with = None):
    main = name + "_main.rs"
    write_file(
        name = name + "_main",
        out = main,
        content = [content],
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

def tool_binary(name, entry, lib, args_as = "lossy"):
    """Declares the binary that runs `entry` of the crate `lib` with all its arguments, as Strings ("lossy") or as OsStrings ("os")."""
    _main_binary(name, _TOOL_MAIN.replace("%{entry}", entry).replace("%{args}", _ARGS[args_as]), lib)

def subcommand_binary(name, entry, lib, subcommand = None, args_as = "lossy", argv0_entry = None, target_compatible_with = None, test_args = None, stderr = None):
    """Declares the binary that runs `entry` of the crate `lib` for `subcommand` (default `name`), and its subcommand_test. `entry` gets the arguments as Strings ("lossy"), as Strings after the subcommand ("named") or as OsStrings ("os"). `argv0_entry` gets all of env::args_os() first and returns the exit code when the program name is one of its own."""
    subcommand = subcommand or name
    by_argv0 = _BY_ARGV0.replace("%{argv0_entry}", argv0_entry) if argv0_entry else ""
    main = _MAIN.replace("%{by_argv0}", by_argv0).replace("%{subcommand}", subcommand).replace("%{entry}", entry).replace("%{args}", _ARGS[args_as])
    _main_binary(name, main, lib, target_compatible_with)
    test = {"args": test_args, "stderr": stderr}
    subcommand_test(
        name = subcommand + "_subcommand_test",
        binary = ":" + name,
        subcommand = subcommand,
        **{key: value for key, value in test.items() if value != None},
    )
