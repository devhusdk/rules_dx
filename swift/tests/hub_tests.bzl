"""The checks on the swiftpm hub BUILD file."""

load("//core/private/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//swift/private/lock:hub.bzl", "build_file")

_PACKAGE = {
    "extra": {
        "swift_products": {"Lib": ["LibCore"]},
        "swift_targets": {
            "LibCore": {
                "deps": ["Helper"],
                "module": "LibCore",
                "path": "Sources/LibCore",
                "product_deps": ["other:Other"],
                "srcs": ["Sources/LibCore/a.swift"],
            },
            "Helper": {
                "deps": [],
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
                "module": "Wrap",
                "path": "Sources/Wrap",
                "product_deps": [],
                "srcs": ["Sources/Wrap/Wrap.swift"],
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
                    _call("load", str(Label("//swift:defs.bzl")), "swift_interop_hint", "swift_library", "swift_library_group"),
                    _call("load", str(Label("//cc:defs.bzl")), "cc_library"),
                ],
                error = "",
            ),
        ),
        expect_equal(
            "a target is a swift_library with its dependency labels that does not fail on upstream warnings",
            _attrs(targets["LibCore"], ["module_name", "srcs", "deps", "warnings_as_errors"]),
            struct(kind = "swift_library", module_name = "LibCore", srcs = ["Sources/LibCore/a.swift"], deps = [":Helper", "//other:Other"], warnings_as_errors = False),
        ),
        expect_equal("a product with another name is an alias", _attrs(targets["Lib"], ["actual"]), struct(kind = "alias", actual = ":LibCore")),
        expect_equal("the only product is the package label", _attrs(targets["lib-pkg"], ["actual"]), struct(kind = "alias", actual = ":Lib")),
        expect_equal(
            "a C target is a cc_library with its include directory and interop hint",
            _attrs(c_targets["CCore"], ["srcs", "hdrs", "defines", "includes", "aspect_hints"]),
            struct(
                kind = "cc_library",
                srcs = _call("+", ["Sources/CCore/ccore.c"], _call("glob", ["Sources/CCore/private/**/*.h"])),
                hdrs = _call("glob", headers),
                defines = [],
                includes = ["Sources/CCore/include", "Sources/CCore/private"],
                aspect_hints = [":CCore_hint"],
            ),
        ),
        expect_equal("the interop hint names the C module", _attrs(c_targets["CCore_hint"], ["module_name"]), struct(kind = "swift_interop_hint", module_name = "CCore")),
        expect_equal("a Swift target has its defines", _attrs(c_targets["Wrap"], ["srcs", "defines", "deps"]), struct(kind = "swift_library", srcs = ["Sources/Wrap/Wrap.swift"], defines = ["WRAP"], deps = [":CCore"])),
        expect_equal("a product with several targets is a group", _attrs(c_targets["Multi"], ["deps"]), struct(kind = "swift_library_group", deps = [":Wrap", ":Extra"])),
    ]

def swift_hub_tests(name, size):
    """Declares the test that runs the swiftpm hub checks."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
        size = size,
    )
