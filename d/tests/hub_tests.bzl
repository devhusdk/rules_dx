"""The checks on the dub hub BUILD file."""

load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "load_tests")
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

def _case(platform, value):
    return '"%s": %s' % (str(Label("//d/private/toolchain:cell_" + platform)), value)

def _checks():
    return [
        expect_contains("a package is a d_library of its name", _FULL, 'd_library(\n    name = "silly",'),
        expect_contains("the sources are globs", _FULL, 'srcs = glob(["source/**/*.d"], allow_empty = True),'),
        expect_contains("a dependency is a label of the hub", _FULL, 'deps = ["//base"],'),
        expect_contains("the import paths are kept", _FULL, 'imports = ["source"],'),
        expect_contains("string imports bring their files", _FULL, 'string_srcs = glob(["source/**/*.di", "views/**"], allow_empty = True),'),
        expect_contains("a package without dependencies has an empty list", _PLAIN, "    deps = [],"),
        expect_contains("a package without string imports reads only interface files", _PLAIN, '    versions = ["Have_base"] + [],\n    string_srcs = glob(["lib/**/*.di"], allow_empty = True),'),
        expect_contains("a package is public", _PLAIN, 'visibility = ["//visibility:public"],'),
        expect_contains("a package keeps its warnings as warnings", _PLAIN, "    warnings_as_errors = False,\n)"),
        expect_contains("a package of only dependencies builds one empty module", _GROUP, 'srcs = ["package_group.d"],'),
        expect_contains("an excluded file is no source", _SETTINGS, 'srcs = glob(["source/**/*.d"], exclude = ["source/app.d"], allow_empty = True),'),
        expect_contains("the versions follow the one of the package", _SETTINGS, 'versions = ["Have_web_d_http"] + ["Static"],'),
        expect_contains("a platform has its own link options", _SETTINGS, _case("linux_arm64", '["-ldl"]')),
        expect_contains("a platform without the field has none", _SETTINGS, _case("macos_arm64", "[]")),
        expect_contains("a platform has its own dependencies", _SETTINGS, _case("windows_x86_64", '["//base", "//winapi"]')),
        expect_contains("a named library is a dependency", _links({"libs": ["ssl", "crypto"]}), 'deps = ["//base"] + ["%s"],' % _SSL),
        expect_contains("a library without a label is left out", _links({"libs": ["crypto"]}), 'deps = ["//base"],'),
        expect_contains("a platform has its own libraries", _links({"settings": [{"libs": ["ssl"], "platforms": ["linux_x86_64"]}]}), _case("linux_x86_64", '["%s"]' % _SSL)),
        expect_contains("another platform has none", _links({"settings": [{"libs": ["ssl"], "platforms": ["linux_x86_64"]}]}), _case("macos_arm64", "[]")),
        expect_equal("the load is the d defs", _PLAIN.split("\n")[0], 'load("%s", "d_library")' % str(Label("//d:defs.bzl"))),
    ]

dub_hub_tests = load_tests(_checks)
