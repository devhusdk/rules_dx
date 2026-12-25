"""The swiftpm hub: one repository whose packages are built from the lock."""

load("//core:pins.bzl", "list_literal", "lock_extension")

visibility(["//swift", "//swift/tests"])

_SWIFT_DEFS = str(Label("//swift:defs.bzl"))
_PACKAGE_BZL = str(Label("//swift/private/lock:package.bzl"))
_CC_DEFS = str(Label("//cc:defs.bzl"))

_HEADER_EXTENSIONS = [".h", ".hh", ".hpp", ".hxx", ".inc"]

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
        defines = target.get("defines", [])
        if target.get("kind") == "clang":
            include = target["include"]
            header_paths = target.get("header_paths", [])
            private = ['"%s/**/*.h"' % path for path in header_paths]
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
                "    defines = %s," % list_literal(defines),
                "    includes = %s," % list_literal([include] + header_paths),
                "    deps = %s," % list_literal(deps),
                '    aspect_hints = [":%s_hint"],' % name,
                "    warnings_as_errors = False,",
                '    visibility = ["//visibility:public"],',
                ")",
                "",
            ]
            continue
        if "language_mode" not in target:
            fail("target %s of %s has no language_mode: delete the lock and run `dx generate --apply`" % (name, package["name"]))
        lines += [
            "swift_package_library(",
            '    name = "%s",' % name,
            '    module_name = "%s",' % target["module"],
            "    srcs = %s," % list_literal(target["srcs"]),
            "    defines = %s," % list_literal(defines),
            "    deps = %s," % list_literal(deps),
            '    language_mode = "%s",' % target["language_mode"],
            "    upcoming_features = %s," % list_literal(target.get("upcoming_features", [])),
            "    experimental_features = %s," % list_literal(target.get("experimental_features", [])),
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
