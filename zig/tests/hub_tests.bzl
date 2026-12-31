"""The checks on the zig hub BUILD file."""

load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//zig/private/lock:hub.bzl", "build_file")

visibility("private")

_WITH_DEPS = build_file({
    "deps": ["xxhash", "known"],
    "extra": {"zig_main": "src/root.zig"},
    "name": "clap",
    "version": "clap-05faf39",
})

_NO_DEPS = build_file({
    "extra": {"zig_main": "main.zig"},
    "name": "known",
    "version": "known-1",
})

_SECOND_VERSION = build_file({
    "extra": {
        "zig_import": "known",
        "zig_main": "main.zig",
    },
    "name": "known_1a2b3c4d",
    "version": "known-2",
})

_WITH_OPTIONS = build_file({
    "extra": {
        "zig_build_options": {"build": ["blocking: bool = false", "name: []const u8 = \"a\""]},
        "zig_main": "main.zig",
    },
    "name": "socket",
    "version": "socket-1",
})

def _target(text, name):
    return build_targets(text)[name]

def _checks():
    return [
        expect_equal("a package is a zig_library of its name", _target(_WITH_DEPS, "clap").kind, "zig_library"),
        expect_equal("the main file is excluded from the sources", _target(_WITH_DEPS, "clap").kwargs["srcs"].kwargs["exclude"], ["build.zig", "src/root.zig"]),
        expect_equal("the package name is the import name", [_target(_WITH_DEPS, "clap").kwargs[key] for key in ["import_name", "main"]], ["clap", "src/root.zig"]),
        expect_equal("a second version keeps the import name of the package", _target(_SECOND_VERSION, "known_1a2b3c4d").kwargs["import_name"], "known"),
        expect_equal("a dependency is a label of the hub", _target(_WITH_DEPS, "clap").kwargs["deps"], ["//xxhash", "//known"]),
        expect_equal("a package without dependencies has an empty list", _target(_NO_DEPS, "known").kwargs["deps"], []),
        expect_equal("a package is public", _target(_NO_DEPS, "known").kwargs["visibility"], ["//visibility:public"]),
        expect_equal("the options of its build.zig are build_options", _target(_WITH_OPTIONS, "socket").kwargs["build_options"], {"build": ["blocking: bool = false", "name: []const u8 = \"a\""]}),
        expect_equal("a package without options sets none", "build_options" in _target(_NO_DEPS, "known").kwargs, False),
        expect_equal("the load is the zig defs", parse_build(_NO_DEPS).calls[0].args, [str(Label("//zig:defs.bzl")), "zig_library"]),
    ]

zig_hub_tests = load_tests(_checks)
