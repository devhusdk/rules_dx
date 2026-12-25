"""Binaries that hold one dx subcommand or one tool."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//cli/prebuilt:tools.bzl", "SUBCOMMAND_BINARIES")
load("//rust:defs.bzl", "rust_binary")

visibility("//...")

_ARGS = {
    "lossy": "map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>()",
    "os": "collect::<Vec<_>>()",
}

_RUN = {
    "lossy": "run",
    "named": "run_named",
    "os": "run_os",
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
    process::exit(%{entry}(&args.%{args}));
}
"""

_MAIN = """\
%{imports}use std::process;

fn main() {
%{by_argv0}    process::exit(dx_subcommand::%{run}("%{subcommand}", %{entry}));
}
"""

def _main_binary(name, content, deps, target_compatible_with = None):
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
        deps = deps,
    )

def tool_binary(name, entry, lib, args_as = "lossy"):
    """Declares the binary that runs `entry` of the crate `lib` with all its arguments, as Strings ("lossy") or as OsStrings ("os")."""
    _main_binary(name, _TOOL_MAIN.replace("%{entry}", entry).replace("%{args}", _ARGS[args_as]), [lib])

def subcommand_binary(name, entry, lib, subcommand = None, args_as = "lossy", argv0_entry = None, target_compatible_with = None):
    """Declares the binary that runs `entry` of the crate `lib` for `subcommand` (default `name`). `entry` gets the arguments as Strings ("lossy"), as Strings after the subcommand ("named") or as OsStrings ("os"). `argv0_entry` gets all of env::args_os() first and returns the exit code when the program name is one of its own."""
    subcommand = subcommand or name
    label = native.package_relative_label(name)
    if subcommand not in SUBCOMMAND_BINARIES or Label(SUBCOMMAND_BINARIES[subcommand]) != label:
        fail("add {} as {} to DX_SUBCOMMANDS or SUBCOMMAND_BINARIES in //cli/prebuilt:tools.bzl, which //tools/testing/subcommands tests".format(label, subcommand))
    imports = "use std::env;\n" if argv0_entry else ""
    by_argv0 = _BY_ARGV0.replace("%{argv0_entry}", argv0_entry) if argv0_entry else ""
    main = _MAIN.replace("%{imports}", imports).replace("%{by_argv0}", by_argv0).replace("%{run}", _RUN[args_as]).replace("%{subcommand}", subcommand).replace("%{entry}", entry)
    _main_binary(name, main, [lib, Label("//cli/subcommand:dx_subcommand")], target_compatible_with)
