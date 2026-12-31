"""The zig hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")

visibility(["//zig", "//zig/tests"])

_ZIG_DEFS = str(Label("//zig:defs.bzl"))

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    name = package["name"]
    main = package["extra"]["zig_main"]
    options = package["extra"].get("zig_build_options")
    return "\n".join([
        'load("%s", "zig_library")' % _ZIG_DEFS,
        "",
        "zig_library(",
        '    name = "%s",' % name,
        '    srcs = glob(["**/*.zig"], exclude = ["build.zig", "%s"], allow_empty = True),' % main,
        '    import_name = "%s",' % package["extra"].get("zig_import", name),
        '    main = "%s",' % main,
        "    deps = %s," % list_literal(["//" + dep for dep in package.get("deps", [])]),
        '    visibility = ["//visibility:public"],',
    ] + (["    build_options = %s," % repr(options)] if options else []) + [
        ")",
        "",
    ])

zig = lock_extension("zig", build_file)
