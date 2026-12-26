"""Binaries that hold one tool."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//rust:defs.bzl", "rust_binary")

visibility("//...")

_ARGS = {
    "lossy": "map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>()",
    "os": "collect::<Vec<_>>()",
}

_TOOL_MAIN = """\
use std::env;
use std::process;

fn main() {
    let args = env::args_os().skip(1);
    process::exit(%{entry}(&args.%{args}));
}
"""

def _main_binary(name, content, deps):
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
        visibility = ["//visibility:public"],
        deps = deps,
    )

def tool_binary(name, entry, lib, args_as = "lossy"):
    """Declares the binary that runs `entry` of the crate `lib` with all its arguments, as Strings ("lossy") or as OsStrings ("os")."""
    _main_binary(name, _TOOL_MAIN.replace("%{entry}", entry).replace("%{args}", _ARGS[args_as]), [lib])
