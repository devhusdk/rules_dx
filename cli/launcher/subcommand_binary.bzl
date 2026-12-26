"""Binaries that hold one dx subcommand or one tool."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//cli/prebuilt:tools.bzl", "SUBCOMMAND_BINARIES")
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

_MAIN = """\
use dx_subcommand::main;

main!(run, "%{subcommand}", %{entry});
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

def subcommand_binary(name, entry, lib):
    """Declares the binary that runs `entry` of the crate `lib` with the arguments after the subcommand `name`, as Strings."""
    label = native.package_relative_label(name)
    if name not in SUBCOMMAND_BINARIES or Label(SUBCOMMAND_BINARIES[name]) != label:
        fail("add {} as {} to DX_SUBCOMMANDS or SUBCOMMAND_BINARIES in //cli/prebuilt:tools.bzl, which //tools/testing/subcommands tests".format(label, name))
    _main_binary(name, _MAIN.replace("%{subcommand}", name).replace("%{entry}", entry), [lib, Label("//cli/subcommand:dx_subcommand")])
