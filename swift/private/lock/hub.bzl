"""The swiftpm hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")

visibility(["//swift", "//swift/tests"])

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

def _standard_flags(target, key):
    """Returns the literal of the flags for a language standard that the package declares: SwiftPM has clang's names, and cl gets its own name, or none for a standard older than its oldest."""
    standard = target.get(key)
    if not standard:
        return "[]"
    cl = _CL_STANDARDS.get(standard.replace("gnu", "c"))
    return "select({%s})" % ", ".join([
        '"%s": %s' % (condition, list_literal(flags))
        for condition, flags in [
            (_CLANG_CL, ["/clang:-std=" + standard]),
            (_MSVC_CL, ["/std:" + cl] if cl else []),
            ("//conditions:default", ["-std=" + standard]),
        ]
    ])

def _header_paths(target):
    """Returns the header search paths of all variants of a target."""
    paths = {}
    for settings in [target] + target.get("variants", {}).values():
        for path in settings.get("header_paths", []):
            paths[path] = True
    return paths.keys()

def _check_language_mode(name, target, package):
    for settings in target.get("variants", {}).values() or [target]:
        if "language_mode" not in settings:
            fail("target %s of %s has no language_mode in swiftpm.lock.json: delete that file and run `dx generate --apply`" % (name, package["name"]))

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    extra = package["extra"]
    lines = [
        'load("%s", "swift_interop_hint", "swift_library_group")' % _SWIFT_DEFS,
        'load("%s", "swift_package_library")' % _PACKAGE_BZL,
        'load("%s", "cc_library")' % _CC_DEFS,
        "",
    ]
    names = {}
    for name, target in extra["swift_targets"].items():
        names[name] = True
        if not target["srcs"]:
            fail("target %s of %s has no sources" % (name, package["name"]))
        for src in target["srcs"]:
            if not src.startswith(target["path"] + "/"):
                fail("source %s of target %s is outside %s" % (src, name, target["path"]))
        deps = [":" + dep for dep in target["deps"]]
        for product_dep in target["product_deps"]:
            identity, product = product_dep.split(":")
            deps.append("//%s:%s" % (identity, product))
        if target.get("kind") == "clang":
            include = target["include"]
            private = ['"%s/**/*.h"' % path for path in _header_paths(target)]
            lines += [
                "swift_interop_hint(",
                '    name = "%s_hint",' % name,
                '    module_name = "%s",' % target["module"],
                ")",
                "",
                "cc_library(",
                '    name = "%s",' % name,
                "    srcs = %s + glob([%s])," % (list_literal(target["srcs"]), ", ".join(private)),
                "    hdrs = glob([%s])," % ", ".join(['"%s/**/*%s"' % (include, ext) for ext in _HEADER_EXTENSIONS]),
                "    defines = %s," % _per_variant(target, lambda settings: settings.get("defines", [])),
                "    conlyopts = %s," % _standard_flags(target, "c_standard"),
                "    cxxopts = %s," % _standard_flags(target, "cxx_standard"),
                "    includes = %s," % _per_variant(target, lambda settings: [include] + settings.get("header_paths", [])),
                "    linkopts = %s," % _per_variant(target, lambda settings: settings.get("linkopts", [])),
                "    deps = %s," % list_literal(deps),
                '    aspect_hints = [":%s_hint"],' % name,
                "    warnings_as_errors = False,",
                '    visibility = ["//visibility:public"],',
                ")",
                "",
            ]
            continue
        _check_language_mode(name, target, package)
        lines += [
            "swift_package_library(",
            '    name = "%s",' % name,
            '    module_name = "%s",' % target["module"],
            "    srcs = %s," % list_literal(target["srcs"]),
            "    deps = %s," % list_literal(deps),
            "    settings = %s," % json.encode({key: target[key] for key in _SWIFT_SETTINGS if key in target}),
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ]
    for product, targets in extra["swift_products"].items():
        if product in names:
            if targets != [product]:
                fail("product %s of %s is also the name of another target" % (product, package["name"]))
        elif len(targets) == 1:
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

swiftpm = lock_extension("swiftpm", build_file)
