"""The dub hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS")

visibility(["//d", "//d/tests"])

_D_DEFS = str(Label("//d:defs.bzl"))
_CELL = str(Label("//d/private/toolchain:cell_"))
_GROUP = "package_group.d"
_WRITE_FILE = str(Label("@bazel_skylib//rules:write_file.bzl"))

def _per_platform(layout, default, keys, literal):
    """Returns the text literal() makes of the named fields, a select if any of them differs by platform."""
    settings = layout.get("settings", [])
    if not [key for setting in settings for key in keys if key in setting]:
        return literal(default)
    cases = {platform: literal({}) for platform in LDC_CELLS}
    for setting in settings:
        for platform in setting["platforms"]:
            cases[platform] = literal(setting)
    return "select({%s})" % ", ".join(['"%s%s": %s' % (_CELL, platform, cases[platform]) for platform in sorted(cases)])

def _list(layout, key):
    """Returns the literal of one list field."""
    return _per_platform(layout, layout, [key], lambda fields: list_literal(fields.get(key, [])))

def _srcs(fields):
    """Returns the literal of the sources, one empty module when there are none."""
    if not fields.get("srcs"):
        return '["%s"]' % _GROUP
    exclude = fields.get("exclude", [])
    return "glob(%s,%s allow_empty = True)" % (
        list_literal(fields["srcs"]),
        " exclude = %s," % list_literal(exclude) if exclude else "",
    )

def _below(directory, pattern):
    """Returns the glob of the files below one directory of the package."""
    return pattern if directory == "." else "%s/%s" % (directory, pattern)

def _read(fields):
    """Returns the literal of the files the compiler reads without compiling them."""
    globs = [_below(path, "**/*.di") for path in fields.get("imports", [])]
    globs += [_below(path, "**") for path in fields.get("string_imports", [])]
    return "glob(%s, allow_empty = True)" % list_literal(globs) if globs else "[]"

def build_file(package, libs = {}):
    """Returns the BUILD file text of a decoded lock package; `libs` holds the label of a C library per name a package links with."""
    name = package["name"]
    layout = package["extra"]["d_library"]
    module = "".join([c if c.isalnum() else "_" for c in name.elems()])
    srcs = _per_platform(layout, layout, ["exclude", "srcs"], _srcs)
    deps = _per_platform(
        layout,
        {"deps": package.get("deps", [])},
        ["deps"],
        lambda fields: list_literal(["//" + dep for dep in fields.get("deps", [])]),
    )
    linked = _per_platform(
        layout,
        layout,
        ["libs"],
        lambda fields: list_literal([str(libs[lib]) for lib in fields.get("libs", []) if lib in libs]),
    )
    if any([lib in libs for fields in [layout] + layout.get("settings", []) for lib in fields.get("libs", [])]):
        deps = "%s + %s" % (deps, linked)
    lines = ['load("%s", "d_library")' % _D_DEFS]
    if _GROUP not in srcs:
        lines.append("")
    else:
        lines += [
            'load("%s", "write_file")' % _WRITE_FILE,
            "",
            "write_file(",
            '    name = "package_group",',
            '    out = "%s",' % _GROUP,
            '    content = ["module package_group_%s;", ""],' % module,
            ")",
            "",
        ]
    lines += [
        "d_library(",
        '    name = "%s",' % name,
        "    srcs = %s," % srcs,
        "    deps = %s," % deps,
        "    imports = %s," % _list(layout, "imports"),
        '    versions = ["Have_%s"] + %s,' % (module, _list(layout, "versions")),
    ]
    linkopts = _list(layout, "linkopts")
    if linkopts != "[]":
        lines.append("    linkopts = %s," % linkopts)
    string_imports = _list(layout, "string_imports")
    if string_imports != "[]":
        lines.append("    string_imports = %s," % string_imports)
    string_srcs = _per_platform(layout, layout, ["imports", "string_imports"], _read)
    if string_srcs != "[]":
        lines.append("    string_srcs = %s," % string_srcs)
    lines += [
        '    visibility = ["//visibility:public"],',
        "    warnings_as_errors = False,",
        ")",
        "",
    ]
    return "\n".join(lines)

dub = lock_extension("dub", build_file, attrs = {
    "libs": attr.string_keyed_label_dict(doc = "The C or C++ library per name that packages link with, such as `ssl` for `-lssl`."),
})
