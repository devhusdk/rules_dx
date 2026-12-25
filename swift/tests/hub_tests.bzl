"""The checks on the swiftpm hub BUILD file."""

load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//swift/private/lock:hub.bzl", "build_file")

visibility("private")

_PACKAGE = {
    "extra": {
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
        "extra": {"swift_products": products, "swift_targets": targets},
        "name": name,
        "version": "1.0.0",
    }

_SAME_NAME = build_file(_package("same", {"Same": ["Same"]}, {"Same": _target("Same")}))
_MANY = build_file(_package("many", {"A": ["A"], "B": ["B"]}, {"A": _target("A"), "B": _target("B")}))
_NONE = build_file(_package("none", {}, {}))
_PACKAGE_NAMED = build_file(_package("A", {"A": ["Core"]}, {"Core": _target("Core")}))

_C_PACKAGE = {
    "extra": {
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

def _call(kind, *args, **kwargs):
    return struct(args = list(args), kind = kind, kwargs = kwargs)

def _attrs(call, keys):
    return struct(kind = call.kind, **{key: call.kwargs.get(key) for key in keys})

def _checks():
    c_targets = build_targets(build_file(_C_PACKAGE))
    targets = build_targets(build_file(_PACKAGE))
    headers = ["Sources/CCore/include/**/*" + ext for ext in [".h", ".hh", ".hpp", ".hxx", ".inc"]]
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
            _attrs(targets["LibCore"], ["module_name", "srcs", "deps", "language_mode", "upcoming_features", "experimental_features"]),
            struct(kind = "swift_package_library", module_name = "LibCore", srcs = ["Sources/LibCore/a.swift"], deps = [":Helper", "//other:Other"], language_mode = "6", upcoming_features = [], experimental_features = []),
        ),
        expect_equal("a product with another name is an alias", _attrs(targets["Lib"], ["actual"]), struct(kind = "alias", actual = ":LibCore")),
        expect_equal("the only product is the package label", _attrs(targets["lib-pkg"], ["actual"]), struct(kind = "alias", actual = ":Lib")),
        expect_equal(
            "a C target is a cc_library with its include directory and interop hint that does not fail on upstream warnings",
            _attrs(c_targets["CCore"], ["srcs", "hdrs", "defines", "includes", "aspect_hints", "warnings_as_errors"]),
            struct(
                kind = "cc_library",
                srcs = _call("+", ["Sources/CCore/ccore.c"], _call("glob", ["Sources/CCore/private/**/*.h"])),
                hdrs = _call("glob", headers),
                defines = [],
                includes = ["Sources/CCore/include", "Sources/CCore/private"],
                aspect_hints = [":CCore_hint"],
                warnings_as_errors = False,
            ),
        ),
        expect_equal("the interop hint names the C module", _attrs(c_targets["CCore_hint"], ["module_name"]), struct(kind = "swift_interop_hint", module_name = "CCore")),
        expect_equal("a Swift target has the defines and language settings of its package", _attrs(c_targets["Wrap"], ["srcs", "defines", "deps", "language_mode", "upcoming_features", "experimental_features"]), struct(kind = "swift_package_library", srcs = ["Sources/Wrap/Wrap.swift"], defines = ["WRAP"], deps = [":CCore"], language_mode = "5", upcoming_features = ["ExistentialAny"], experimental_features = ["AccessLevelOnImport"])),
        expect_equal("a product with several targets is a group", _attrs(c_targets["Multi"], ["deps"]), struct(kind = "swift_library_group", deps = [":Wrap", ":Extra"])),
    ]

swift_hub_tests = load_tests(_checks)
