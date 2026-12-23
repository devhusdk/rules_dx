"""The dub hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")

visibility(["//d", "//d/tests"])

_D_DEFS = str(Label("//d:defs.bzl"))

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    name = package["name"]
    layout = package["extra"]["d_library"]
    string_imports = layout.get("string_imports", [])
    lines = [
        'load("%s", "d_library")' % _D_DEFS,
        "",
        "d_library(",
        '    name = "%s",' % name,
        "    srcs = glob(%s, allow_empty = True)," % list_literal(layout["srcs"]),
        "    deps = %s," % list_literal(["//" + dep for dep in package.get("deps", [])]),
        "    imports = %s," % list_literal(layout["imports"]),
    ]
    if string_imports:
        lines += [
            "    string_imports = %s," % list_literal(string_imports),
            "    string_srcs = glob(%s)," % list_literal(["%s/**" % path for path in string_imports]),
        ]
    lines += [
        '    visibility = ["//visibility:public"],',
        "    warnings_as_errors = False,",
        ")",
        "",
    ]
    return "\n".join(lines)

dub = lock_extension("dub", build_file)
