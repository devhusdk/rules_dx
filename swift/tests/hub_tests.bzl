"""The checks on the swiftpm hub BUILD file."""

load("//core:pins.bzl", "lock_problems")
load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//swift/private/lock:hub.bzl", "build_file", "swiftpm_problems")

visibility("private")

_PACKAGE = {
    "extra": {
        "swift_c_standard": None,
        "swift_cxx_standard": None,
        "swift_resources": {},
        "swift_products": {"Lib": ["LibCore"]},
        "swift_targets": {
            "LibCore": {
                "deps": ["Helper"],
                "language_mode": "6",
                "module": "LibCore",
                "path": "Sources/LibCore",
                "product_deps": ["other:Other"],
                "srcs": ["Sources/LibCore/a.swift"],
            },
            "Helper": {
                "deps": [],
                "language_mode": "6",
                "module": "Helper",
                "path": "Sources/Helper",
                "product_deps": [],
                "srcs": ["Sources/Helper/b.swift"],
            },
        },
    },
    "name": "lib-pkg",
    "version": "1.0.0",
}

def _target(name, deps = []):
    return {
        "deps": deps,
        "language_mode": "6",
        "module": name,
        "path": "Sources/" + name,
        "product_deps": [],
        "srcs": ["Sources/%s/a.swift" % name],
    }

def _package(name, products, targets):
    return {
        "extra": {"swift_c_standard": None, "swift_cxx_standard": None, "swift_products": products, "swift_resources": {}, "swift_targets": targets},
        "name": name,
        "version": "1.0.0",
    }

_SAME_NAME = build_file(_package("same", {"Same": ["Same"]}, {"Same": _target("Same")}))
_MANY = build_file(_package("many", {"A": ["A"], "B": ["B"]}, {"A": _target("A"), "B": _target("B")}))
_NONE = build_file(_package("none", {}, {}))
_PACKAGE_NAMED = build_file(_package("A", {"A": ["Core"]}, {"Core": _target("Core")}))

_C_PACKAGE = {
    "extra": {
        "swift_c_standard": "gnu18",
        "swift_cxx_standard": "c++11",
        "swift_resources": {},
        "swift_products": {"Multi": ["Wrap", "Extra"]},
        "swift_targets": {
            "CCore": {
                "deps": [],
                "header_paths": ["Sources/CCore/private"],
                "include": "Sources/CCore/include",
                "kind": "clang",
                "module": "CCore",
                "path": "Sources/CCore",
                "product_deps": [],
                "srcs": ["Sources/CCore/ccore.c"],
            },
            "Wrap": {
                "defines": ["WRAP"],
                "linkopts": ["-lz"],
                "deps": ["CCore"],
                "experimental_features": ["AccessLevelOnImport"],
                "language_mode": "5",
                "module": "Wrap",
                "path": "Sources/Wrap",
                "product_deps": [],
                "srcs": ["Sources/Wrap/Wrap.swift"],
                "upcoming_features": ["ExistentialAny"],
            },
            "Extra": _target("Extra"),
        },
    },
    "name": "multi",
    "version": "1.0.0",
}

_MIXED = _package("mixed", {"Tools": ["Tools", "Helper"], "Alone": ["Helper"], "CMapped": ["CMapped"]}, {
    "Tools": _target("Tools", deps = ["Alone", "CSystem"]),
    "Alone": _target("Alone"),
    "Helper": _target("Helper", deps = ["Tools"]),
    "CMapped": {
        "copts": ["-fno-builtin"],
        "defines": ["_GNU_SOURCE"],
        "deps": ["CSystem"],
        "include": "Sources/CMapped/include",
        "kind": "clang",
        "module": "CMapped",
        "module_map": "Sources/CMapped/include/module.modulemap",
        "path": "Sources/CMapped",
        "product_deps": [],
        "srcs": ["Sources/CMapped/c.c"],
    },
    "CSystem": {
        "deps": [],
        "include": "Sources/CSystem",
        "kind": "system",
        "module": "CSystem",
        "module_map": "Sources/CSystem/module.modulemap",
        "path": "Sources/CSystem",
        "product_deps": [],
        "srcs": [],
    },
})

_CLANG_CL = str(Label("@rules_cc//cc/compiler:clang-cl"))
_MSVC_CL = str(Label("@rules_cc//cc/compiler:msvc-cl"))
_LINUX_DEBUG = str(Label("//swift/private/platforms:linux_debug"))
_WINDOWS_DEBUG = str(Label("//swift/private/platforms:windows_debug"))

_SWIFT_VARIANTS = {
    "linux_debug": {"defines": ["POSIX"], "language_mode": "5"},
    "windows_debug": {"language_mode": "6"},
}

_VARIANTS = _package("variants", {"Lib": ["Lib"], "CLib": ["CLib"]}, {
    "Lib": {
        "deps": [],
        "module": "Lib",
        "path": "Sources/Lib",
        "product_deps": [],
        "srcs": ["Sources/Lib/a.swift"],
        "variants": _SWIFT_VARIANTS,
    },
    "CLib": {
        "deps": [],
        "include": "Sources/CLib/include",
        "kind": "clang",
        "module": "CLib",
        "path": "Sources/CLib",
        "product_deps": [],
        "srcs": ["Sources/CLib/c.c"],
        "variants": {
            "linux_debug": {"defines": ["POSIX"], "linkopts": ["-lz"]},
            "windows_debug": {"header_paths": ["Sources/CLib/win"]},
        },
    },
})

def _c_target(path, include, src, **settings):
    return dict(settings, deps = [], include = include, kind = "clang", module = "C", path = path, product_deps = [], srcs = [src])

_C_PATHS = _package("paths", {}, {
    "Root": _c_target(".", "api", "src/root.c", header_paths = ["src", "."]),
    "RootHeaders": _c_target(".", ".", "root.c"),
    "Flat": _c_target("flat", "flat", "flat/flat.c", header_paths = ["flat"]),
    "Sibling": _c_target("Sources/Sibling", "Sources/Sibling/include", "Sources/Sibling/a.c", header_paths = ["Sources/Sibling/private", "Sources/Shared"]),
    "Prefix": _c_target("Sources/C", "Sources/C/include", "Sources/C/a.c", header_paths = ["Sources/CShared"]),
    "Above": _c_target("Sources/Above", "Sources/Above/include", "Sources/Above/a.c", header_paths = ["."]),
    "Platform": _c_target("Sources/Platform", "Sources/Platform/include", "Sources/Platform/a.c", variants = {
        "linux_debug": {"header_paths": ["Sources/Posix"]},
        "linux_release": {"header_paths": ["Sources/Posix"]},
        "windows_debug": {"header_paths": ["Sources/Win"]},
    }),
})

def _call(kind, *args, **kwargs):
    return struct(args = list(args), kind = kind, kwargs = kwargs)

def _attrs(call, keys):
    return struct(kind = call.kind, **{key: call.kwargs.get(key) for key in keys})

def _lock_problems(extra):
    lock = {
        "packages": [{
            "archives": [{"sha256": "0" * 64, "urls": ["https://example.com/a.tar.gz"]}],
            "extra": extra,
            "name": "a",
            "version": "1.0.0",
        }],
        "schema": 1,
    }
    return lock_problems(lock) or swiftpm_problems(lock)

def _lock_checks():
    return [
        expect_equal(
            "a lock from before the language standards names the command that rewrites it",
            [_lock_problems(extra) for extra in [{}, {"swift_cxx_standard": "c++20"}]],
            [["package a has no record of its %s: run `dx generate --apply`" % what for what in ["C and C++ language standards", "resources"]]] * 2,
        ),
        expect_equal(
            "a package may declare no language standard",
            _lock_problems({"swift_c_standard": None, "swift_cxx_standard": None, "swift_resources": {}}),
            [],
        ),
    ]

def _headers(path):
    prefix = "" if path == "." else path + "/"
    return [prefix + "**/*" + extension for extension in [".h", ".hh", ".hpp", ".hxx", ".inc"]]

def _c_path_checks():
    targets = build_targets(build_file(_C_PATHS))
    return [
        expect_equal(
            "the headers of C target %s are declared: those in its folder and in each search path outside it" % name,
            _attrs(targets[name], ["srcs", "hdrs"]),
            struct(
                kind = "cc_library",
                srcs = _call("+", [src], _call("glob", [pattern for path in paths for pattern in _headers(path)], allow_empty = True, exclude = _headers(include))),
                hdrs = _call("glob", _headers(include), allow_empty = True),
            ),
        )
        for name, src, paths, include in [
            ("Root", "src/root.c", ["."], "api"),
            ("RootHeaders", "root.c", ["."], "."),
            ("Flat", "flat/flat.c", ["flat"], "flat"),
            ("Sibling", "Sources/Sibling/a.c", ["Sources/Sibling", "Sources/Shared"], "Sources/Sibling/include"),
            ("Prefix", "Sources/C/a.c", ["Sources/C", "Sources/CShared"], "Sources/C/include"),
            ("Above", "Sources/Above/a.c", ["Sources/Above", "."], "Sources/Above/include"),
            ("Platform", "Sources/Platform/a.c", ["Sources/Platform", "Sources/Posix", "Sources/Win"], "Sources/Platform/include"),
        ]
    ]

def _mixed_checks():
    targets = build_targets(build_file(_MIXED))
    return [
        expect_equal(
            "a product keeps its name when a target that is not its only one has the same name",
            [_attrs(targets[name], ["actual", "deps"]) for name in ["Tools", "Alone"]],
            [
                struct(kind = "swift_library_group", actual = None, deps = [":Tools_target", ":Helper"]),
                struct(kind = "alias", actual = ":Helper", deps = None),
            ],
        ),
        expect_equal(
            "a target depends on the targets of its package, not on the products with their names",
            [_attrs(targets[name], ["deps", "module_name"]) for name in ["Tools_target", "Helper"]],
            [
                struct(kind = "swift_package_library", deps = [":Alone_target", ":CSystem"], module_name = "Tools"),
                struct(kind = "swift_package_library", deps = [":Tools_target"], module_name = "Helper"),
            ],
        ),
        expect_equal(
            "the defines and flags of a C target stay in it, and it links into programs only",
            _attrs(targets["CMapped"], ["copts", "defines", "local_defines", "linkstatic"]),
            struct(
                kind = "cc_library",
                # Why: the hub turns off warnings for third-party C.
                copts = _call("+", ["-w"], ["-fno-builtin"]),
                defines = None,
                local_defines = _call("+", ["SWIFT_PACKAGE=1"], ["_GNU_SOURCE"]),
                linkstatic = True,
            ),
        ),
        expect_equal(
            "a system library has its headers and no sources",
            _attrs(targets["CSystem"], ["srcs", "hdrs", "includes", "aspect_hints"]),
            struct(
                kind = "cc_library",
                srcs = None,
                hdrs = _call("glob", _headers("Sources/CSystem"), allow_empty = True),
                includes = ["Sources/CSystem"],
                aspect_hints = [":CSystem_hint"],
            ),
        ),
        expect_equal(
            "the interop hint of a C target uses the module map of the package, if it has one",
            [_attrs(targets[name + "_hint"], ["module_name", "module_map"]) for name in ["CMapped", "CSystem"]],
            [
                struct(kind = "swift_interop_hint", module_name = name, module_map = path + "/module.modulemap")
                for name, path in [("CMapped", "Sources/CMapped/include"), ("CSystem", "Sources/CSystem")]
            ],
        ),
    ]

_RESOURCE_PACKAGE = _package("res", {"Data": ["Data"], "Plain": ["Plain"]}, {"Data": _target("Data"), "Plain": _target("Plain")})
_RESOURCES = build_file(_RESOURCE_PACKAGE | {"extra": _RESOURCE_PACKAGE["extra"] | {
    "swift_resources": {"Data": {"copied_resources": ["Sources/Data/Kept"], "resources": ["Sources/Data/a.txt"]}},
}})

def _resource_checks():
    targets = build_targets(_RESOURCES)
    return [
        expect_equal(
            "a Swift target takes the resources of the lock, and globs what it copies",
            [_attrs(targets[name], ["resources", "copied_resources"]) for name in ["Data", "Plain"]],
            [
                struct(
                    kind = "swift_package_library",
                    resources = _call("+", ["Sources/Data/a.txt"], _call("glob", ["Sources/Data/Kept", "Sources/Data/Kept/**"], allow_empty = True)),
                    copied_resources = ["Sources/Data/Kept"],
                ),
                struct(kind = "swift_package_library", resources = None, copied_resources = None),
            ],
        ),
    ]

def _checks():
    c_targets = build_targets(build_file(_C_PACKAGE))
    targets = build_targets(build_file(_PACKAGE))
    variants = build_targets(build_file(_VARIANTS))
    return [
        expect_equal("a product named like its target has only the package alias", {name: call.kwargs["actual"] for name, call in build_targets(_SAME_NAME).items() if call.kind == "alias"}, {"same": ":Same"}),
        expect_equal("a product named like the package has no second alias", {name: call.kwargs["actual"] for name, call in build_targets(_PACKAGE_NAMED).items() if call.kind == "alias"}, {"A": ":Core"}),
        expect_equal("several products have no package label", sorted(build_targets(_MANY).keys()), ["A", "B"]),
        expect_equal(
            "no product leaves only the load",
            parse_build(_NONE),
            struct(
                calls = [
                    _call("load", str(Label("//swift:defs.bzl")), "swift_interop_hint", "swift_library_group"),
                    _call("load", str(Label("//swift/private/lock:package.bzl")), "swift_package_library"),
                    _call("load", str(Label("//cc:defs.bzl")), "cc_library"),
                ],
                error = "",
            ),
        ),
        expect_equal(
            "a target has its sources, dependency labels and language mode",
            _attrs(targets["LibCore"], ["module_name", "srcs", "deps", "settings"]),
            struct(kind = "swift_package_library", module_name = "LibCore", srcs = ["Sources/LibCore/a.swift"], deps = [":Helper", "//other:Other"], settings = {"language_mode": "6"}),
        ),
        expect_equal(
            "the targets of a package share its name, so one can use the `package` declarations of another",
            [_attrs(targets[name], ["package_name"]) for name in ["LibCore", "Helper"]],
            [struct(kind = "swift_package_library", package_name = "lib-pkg")] * 2,
        ),
        expect_equal("a product with another name is an alias", _attrs(targets["Lib"], ["actual"]), struct(kind = "alias", actual = ":LibCore")),
        expect_equal("the only product is the package label", _attrs(targets["lib-pkg"], ["actual"]), struct(kind = "alias", actual = ":Lib")),
        expect_equal(
            "a C target is a cc_library with its include directory, the headers beside its sources, and an interop hint that does not fail on upstream warnings or an absent kind of header",
            _attrs(c_targets["CCore"], ["srcs", "hdrs", "local_defines", "includes", "aspect_hints", "warnings_as_errors", "copts"]),
            struct(
                kind = "cc_library",
                srcs = _call("+", ["Sources/CCore/ccore.c"], _call("glob", _headers("Sources/CCore"), allow_empty = True, exclude = _headers("Sources/CCore/include"))),
                hdrs = _call("glob", _headers("Sources/CCore/include"), allow_empty = True),
                local_defines = _call("+", ["SWIFT_PACKAGE=1"], []),
                includes = ["Sources/CCore/include", "Sources/CCore/private"],
                aspect_hints = [":CCore_hint"],
                warnings_as_errors = False,
                # Why: the hub turns off warnings for third-party C.
                copts = _call("+", ["-w"], []),
            ),
        ),
        expect_equal(
            "a C target compiles with the language standards of its package",
            _attrs(c_targets["CCore"], ["conlyopts", "cxxopts"]),
            struct(
                kind = "cc_library",
                conlyopts = _call("select", {_CLANG_CL: ["/clang:-std=gnu18"], _MSVC_CL: ["/std:c17"], "//conditions:default": ["-std=gnu18"]}),
                cxxopts = _call("select", {_CLANG_CL: ["-Xclang", "-std=c++11"], _MSVC_CL: [], "//conditions:default": ["-std=c++11"]}),
            ),
        ),
        expect_equal(
            "a C target of a package with no language standard has the default of the compiler",
            _attrs(variants["CLib"], ["conlyopts", "cxxopts"]),
            struct(kind = "cc_library", conlyopts = [], cxxopts = []),
        ),
        expect_equal("the interop hint names the C module", _attrs(c_targets["CCore_hint"], ["module_name"]), struct(kind = "swift_interop_hint", module_name = "CCore")),
        expect_equal(
            "a Swift target has the settings of its package",
            _attrs(c_targets["Wrap"], ["srcs", "deps", "settings"]),
            struct(
                kind = "swift_package_library",
                srcs = ["Sources/Wrap/Wrap.swift"],
                deps = [":CCore"],
                settings = {"defines": ["WRAP"], "experimental_features": ["AccessLevelOnImport"], "language_mode": "5", "linkopts": ["-lz"], "upcoming_features": ["ExistentialAny"]},
            ),
        ),
        expect_equal("a Swift target keeps settings that differ by platform", _attrs(variants["Lib"], ["settings"]), struct(kind = "swift_package_library", settings = {"variants": _SWIFT_VARIANTS})),
        expect_equal(
            "a C target selects settings that differ by platform",
            _attrs(variants["CLib"], ["srcs", "local_defines", "includes", "linkopts"]),
            struct(
                kind = "cc_library",
                srcs = _call("+", ["Sources/CLib/c.c"], _call("glob", _headers("Sources/CLib"), allow_empty = True, exclude = _headers("Sources/CLib/include"))),
                local_defines = _call("+", ["SWIFT_PACKAGE=1"], _call("select", {_LINUX_DEBUG: ["POSIX"], _WINDOWS_DEBUG: []})),
                includes = _call("select", {_LINUX_DEBUG: ["Sources/CLib/include"], _WINDOWS_DEBUG: ["Sources/CLib/include", "Sources/CLib/win"]}),
                linkopts = _call("select", {_LINUX_DEBUG: ["-lz"], _WINDOWS_DEBUG: []}),
            ),
        ),
        expect_equal("a product with several targets is a group", _attrs(c_targets["Multi"], ["deps"]), struct(kind = "swift_library_group", deps = [":Wrap", ":Extra"])),
    ]

swift_hub_tests = load_tests(_checks, _c_path_checks, _lock_checks, _mixed_checks, _resource_checks)
