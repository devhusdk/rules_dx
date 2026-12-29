"""The swiftpm hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")

visibility(["//swift", "//swift/tests", "//swift/tests/fixtures/language_standards"])

_SWIFT_DEFS = str(Label("//swift:defs.bzl"))
_PACKAGE_BZL = str(Label("//swift/private/lock:package.bzl"))
_CC_DEFS = str(Label("//cc:defs.bzl"))

_PLATFORMS = str(Label("//swift/private/platforms:BUILD.bazel")).removesuffix("BUILD.bazel")

_SWIFT_SETTINGS = ["copts", "defines", "experimental_features", "language_mode", "linkopts", "upcoming_features", "variants"]

_CLANG_CL = str(Label("@rules_cc//cc/compiler:clang-cl"))
_MSVC_CL = str(Label("@rules_cc//cc/compiler:msvc-cl"))

_CL_STANDARDS = {
    "c++14": "c++14",
    "c++17": "c++17",
    "c++1z": "c++17",
    "c++20": "c++20",
    "c++2b": "c++latest",
    "c11": "c11",
    "c17": "c17",
    "c18": "c17",
    "c2x": "clatest",
    "iso9899:2011": "c11",
    "iso9899:2017": "c17",
    "iso9899:2018": "c17",
}

_HEADER_EXTENSIONS = [".h", ".hh", ".hpp", ".hxx", ".inc"]

def _per_variant(target, value):
    """Returns the literal of the list that value() reads from a target's settings, a select if they differ by platform."""
    variants = target.get("variants")
    if not variants:
        return list_literal(value(target))
    return "select({%s})" % ", ".join([
        '"%s%s": %s' % (_PLATFORMS, variant, list_literal(value(settings)))
        for variant, settings in variants.items()
    ])

def standard_flags(standard):
    """Returns the flags for a language standard by compiler condition.

    SwiftPM has clang's names. MSVC's cl gets its own name, or none for a
    standard older than its oldest. The toolchain of clang-cl sets a C++
    standard with /std:, which only another /std: replaces without a warning.
    /std: also decides how clang-cl parses templates, so clang's name follows it
    where cl has another name or none.
    """
    cl = _CL_STANDARDS.get(standard.replace("gnu", "c"))
    cl_flags = ["/std:" + cl] if cl else []
    if "++" not in standard:
        clang_cl_flags = ["/clang:-std=" + standard]
    elif cl == standard:
        clang_cl_flags = cl_flags
    else:
        clang_cl_flags = cl_flags + ["-Xclang", "-std=" + standard]
    return {
        _CLANG_CL: clang_cl_flags,
        _MSVC_CL: cl_flags,
        "//conditions:default": ["-std=" + standard],
    }

def _standard_flags_literal(standard):
    """Returns the literal of the flags for the language standard that a package declares, or None."""
    if not standard:
        return "[]"
    return "select({%s})" % ", ".join([
        '"%s": %s' % (condition, list_literal(flags))
        for condition, flags in standard_flags(standard).items()
    ])

def _is_below(path, directory):
    return directory == "." or path == directory or path.startswith(directory + "/")

def _headers(*paths):
    """Returns the literal of the patterns for the headers below directories, where "." is the package root."""
    return list_literal([
        "%s**/*%s" % ("" if path == "." else path + "/", extension)
        for path in paths
        for extension in _HEADER_EXTENSIONS
    ])

def _header_roots(target):
    """Returns the folder of a C target, and its header search paths outside that folder on any platform."""
    roots = {target["path"]: True}
    for settings in target.get("variants", {"": target}).values():
        for path in settings.get("header_paths", []):
            if not _is_below(path, target["path"]):
                roots[path] = True
    return roots.keys()

def _resource_lines(recorded):
    """Returns the lines of the resource attrs of a Swift target."""
    processed = recorded.get("resources", [])
    copied = recorded.get("copied_resources", [])
    if not processed and not copied:
        return []
    patterns = [pattern for path in copied for pattern in [path, path + "/**"]]
    value = list_literal(processed)
    if copied:
        value = "%s + glob(%s, allow_empty = True)" % (value, list_literal(patterns))
    lines = ["    resources = %s," % value]
    if copied:
        lines.append("    copied_resources = %s," % list_literal(copied))
    return lines

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    extra = package["extra"]
    lines = [
        'load("%s", "swift_interop_hint", "swift_library_group")' % _SWIFT_DEFS,
        'load("%s", "swift_package_library")' % _PACKAGE_BZL,
        'load("%s", "cc_library")' % _CC_DEFS,
        "",
    ]
    labels = {
        name: name + "_target" if extra["swift_products"].get(name, [name]) != [name] else name
        for name in extra["swift_targets"]
    }
    names = {}
    for target_name, target in extra["swift_targets"].items():
        name = labels[target_name]
        names[name] = True
        if target.get("kind") == "system":
            lines += [
                "swift_interop_hint(",
                '    name = "%s_hint",' % name,
                '    module_name = "%s",' % target["module"],
                '    module_map = "%s",' % target["module_map"],
                ")",
                "",
                "cc_library(",
                '    name = "%s",' % name,
                "    hdrs = glob(%s, allow_empty = True)," % _headers(target["include"]),
                "    includes = %s," % list_literal([target["include"]]),
                '    aspect_hints = [":%s_hint"],' % name,
                "    warnings_as_errors = False,",
                '    visibility = ["//visibility:public"],',
                ")",
                "",
            ]
            continue
        if not target["srcs"]:
            fail("target %s of %s has no sources" % (name, package["name"]))
        for src in target["srcs"]:
            if not _is_below(src, target["path"]):
                fail("source %s of target %s is outside %s" % (src, name, target["path"]))
        deps = [":" + labels[dep] for dep in target["deps"]]
        for product_dep in target["product_deps"]:
            identity, product = product_dep.split(":")
            deps.append("//%s:%s" % (identity, product))
        if target.get("kind") == "clang":
            include = target["include"]
            lines += [
                "swift_interop_hint(",
                '    name = "%s_hint",' % name,
                '    module_name = "%s",' % target["module"],
            ] + (['    module_map = "%s",' % target["module_map"]] if "module_map" in target else []) + [
                ")",
                "",
                "cc_library(",
                '    name = "%s",' % name,
                "    srcs = %s + glob(%s, allow_empty = True, exclude = %s)," % (list_literal(target["srcs"]), _headers(*_header_roots(target)), _headers(include)),
                "    hdrs = glob(%s, allow_empty = True)," % _headers(include),
                '    local_defines = ["SWIFT_PACKAGE=1"] + %s,' % _per_variant(target, lambda settings: settings.get("defines", [])),
                "    conlyopts = %s," % _standard_flags_literal(extra["swift_c_standard"]),
                "    cxxopts = %s," % _standard_flags_literal(extra["swift_cxx_standard"]),
                "    includes = %s," % _per_variant(target, lambda settings: [include] + settings.get("header_paths", [])),
                "    linkopts = %s," % _per_variant(target, lambda settings: settings.get("linkopts", [])),
                "    deps = %s," % list_literal(deps),
                '    aspect_hints = [":%s_hint"],' % name,
                "    linkstatic = True,",
                "    warnings_as_errors = False,",
                '    copts = ["-w"] + %s,' % _per_variant(target, lambda settings: settings.get("copts", [])),
                '    visibility = ["//visibility:public"],',
                ")",
                "",
            ]
            continue
        lines += [
            "swift_package_library(",
            '    name = "%s",' % name,
            '    module_name = "%s",' % target["module"],
            '    package_name = "%s",' % package["name"],
            "    srcs = %s," % list_literal(target["srcs"]),
            "    deps = %s," % list_literal(deps),
            "    settings = %s," % json.encode({key: target[key] for key in _SWIFT_SETTINGS if key in target}),
        ] + _resource_lines(extra["swift_resources"].get(target_name, {})) + [
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ]
    for product, targets in extra["swift_products"].items():
        if product in names:
            continue
        targets = [labels[target] for target in targets]
        if len(targets) == 1:
            names[product] = True
            lines += [
                "alias(",
                '    name = "%s",' % product,
                '    actual = ":%s",' % targets[0],
                '    visibility = ["//visibility:public"],',
                ")",
                "",
            ]
        else:
            names[product] = True
            lines += [
                "swift_library_group(",
                '    name = "%s",' % product,
                "    deps = %s," % list_literal([":" + target for target in targets]),
                '    visibility = ["//visibility:public"],',
                ")",
                "",
            ]
    products = extra["swift_products"]
    if package["name"] not in names and len(products) == 1:
        lines += [
            "alias(",
            '    name = "%s",' % package["name"],
            '    actual = ":%s",' % products.keys()[0],
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ]
    return "\n".join(lines)

def swiftpm_problems(lock):
    """Returns why a decoded dx lock that `lock_problems` accepts lacks what the hub needs: one message per problem, empty when it has all."""
    return [
        "package %s has no record of its %s: run `dx generate --apply`" % (package["name"], what)
        for package in lock["packages"]
        for what, keys in [
            ("C and C++ language standards", ["swift_c_standard", "swift_cxx_standard"]),
            ("resources", ["swift_resources"]),
        ]
        if not all([key in package.get("extra", {}) for key in keys])
    ]

swiftpm = lock_extension("swiftpm", build_file, swiftpm_problems)
