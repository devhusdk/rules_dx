"""The checks on the dub hub BUILD file."""

load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//d/private/lock:hub.bzl", "build_file")

visibility("private")

_FULL = build_file({
    "deps": ["base"],
    "extra": {"d_library": {
        "imports": ["source"],
        "srcs": ["source/**/*.d"],
        "string_imports": ["views"],
    }},
    "name": "silly",
    "version": "1.1.1",
})

_PLAIN = build_file({
    "extra": {"d_library": {"imports": ["lib"], "srcs": ["lib/**/*.d"]}},
    "name": "base",
    "version": "0.2.3",
})

_GROUP = build_file({
    "deps": ["web-http"],
    "extra": {"d_library": {"imports": [], "srcs": []}},
    "name": "web.http",
    "version": "0.2.3",
})

_SETTINGS = build_file({
    "deps": ["base", "winapi"],
    "extra": {"d_library": {
        "exclude": ["source/app.d"],
        "imports": ["source"],
        "settings": [
            {"deps": ["base"], "linkopts": ["-ldl"], "platforms": ["linux_arm64", "linux_x86_64"]},
            {"deps": ["base"], "platforms": ["macos_arm64"]},
            {"deps": ["base", "winapi"], "platforms": ["windows_arm64", "windows_x86_64"]},
        ],
        "srcs": ["source/**/*.d"],
        "versions": ["Static"],
    }},
    "name": "web-d.http",
    "version": "1.0.0",
})

def _links(layout):
    """Returns the BUILD file of a package with `layout` in a hub that knows only the library ssl."""
    return build_file(
        {"deps": ["base"], "extra": {"d_library": layout}, "name": "tls", "version": "1.0.0"},
        libs = {"ssl": Label("//third_party/ssl")},
    )

_SSL = str(Label("//third_party/ssl"))

_SSL_ON_LINUX = {"settings": [{"libs": ["ssl"], "platforms": ["linux_x86_64"]}]}

def _library(text):
    return [call for call in build_targets(text).values() if call.kind == "d_library"][0]

def _globbed(call):
    return (call.args[0], call.kwargs.get("exclude"), call.kwargs["allow_empty"])

def _on(value, platform):
    selects = value.args if value.kind == "+" else [value]
    cell = str(Label("//d/private/toolchain:cell_" + platform))
    return [item for part in selects if type(part) == "struct" for item in part.args[0][cell]]

def _checks():
    return [
        expect_equal("a package is a d_library of its name", _library(_FULL).kind, "d_library"),
        expect_equal("the sources are globs", _globbed(_library(_FULL).kwargs["srcs"]), (["source/**/*.d"], None, True)),
        expect_equal("a dependency is a label of the hub", _library(_FULL).kwargs["deps"], ["//base"]),
        expect_equal("the import paths are kept", _library(_FULL).kwargs["imports"], ["source"]),
        expect_equal("string imports bring their files", _globbed(_library(_FULL).kwargs["string_srcs"]), (["source/**/*.di", "views/**"], None, True)),
        expect_equal("a package without dependencies has an empty list", _library(_PLAIN).kwargs["deps"], []),
        expect_equal("a package without string imports reads only interface files", _globbed(_library(_PLAIN).kwargs["string_srcs"]), (["lib/**/*.di"], None, True)),
        expect_equal("a package without settings versions only itself", _library(_PLAIN).kwargs["versions"].args, [["Have_base"], []]),
        expect_equal("a package is public", _library(_PLAIN).kwargs["visibility"], ["//visibility:public"]),
        expect_equal("a package keeps its warnings as warnings", _library(_PLAIN).kwargs["warnings_as_errors"], False),
        expect_equal("a package of only dependencies builds one empty module", _library(_GROUP).kwargs["srcs"], ["package_group.d"]),
        expect_equal("an excluded file is no source", _globbed(_library(_SETTINGS).kwargs["srcs"]), (["source/**/*.d"], ["source/app.d"], True)),
        expect_equal("the versions follow the one of the package", _library(_SETTINGS).kwargs["versions"].args, [["Have_web_d_http"], ["Static"]]),
        expect_equal("a platform has its own link options", _on(_library(_SETTINGS).kwargs["linkopts"], "linux_arm64"), ["-ldl"]),
        expect_equal("a platform without the field has none", _on(_library(_SETTINGS).kwargs["linkopts"], "macos_arm64"), []),
        expect_equal("a platform has its own dependencies", _on(_library(_SETTINGS).kwargs["deps"], "windows_x86_64"), ["//base", "//winapi"]),
        expect_equal("a named library is a dependency", _library(_links({"libs": ["ssl", "crypto"]})).kwargs["deps"].args, [["//base"], [_SSL]]),
        expect_equal("a library without a label is left out", _library(_links({"libs": ["crypto"]})).kwargs["deps"], ["//base"]),
        expect_equal("a platform has its own libraries", _on(_library(_links(_SSL_ON_LINUX)).kwargs["deps"], "linux_x86_64"), [_SSL]),
        expect_equal("another platform has none", _on(_library(_links(_SSL_ON_LINUX)).kwargs["deps"], "macos_arm64"), []),
        expect_equal("the load is the d defs", parse_build(_PLAIN).calls[0].args, [str(Label("//d:defs.bzl")), "d_library"]),
    ]

dub_hub_tests = load_tests(_checks)
