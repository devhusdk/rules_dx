"""Unit tests for the Dart staging helpers."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":dart_context.bzl", "DART_ANALYZE", "DART_FORMAT", "dart_config_packages", "dart_merge_packages", "dart_package_entry", "dart_pubspec_stubs")

visibility(["//core/quality/tests"])

def _pkg(name, package_root, language_version = ""):
    return struct(package_name = name, package_root = package_root, language_version = language_version)

_PACKAGES = [
    _pkg("app", "", "3.4"),
    _pkg("lib_a", "pkgs/a"),
    _pkg("collection", "../dx_dart_deps+collection", "3.4"),
    _pkg("sub", "../repo/sub"),
]

_LINTS = _pkg("lints", "../dx_dart_deps+lints")

def _entries(packages, mode):
    return [json.decode(dart_package_entry(pkg)) for pkg in dart_config_packages(packages, mode)]

_CHECKED = ["pkgs/a/lib/a.dart", "pkgs/b/lib/b.dart"]

def _stubs(packages):
    return {stub.path: stub for stub in dart_pubspec_stubs(packages, _CHECKED)}

def _stub_paths(packages, checked):
    return [stub.path for stub in dart_pubspec_stubs(packages, checked)]

def dart_context_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("format lists in-repo packages only", [e["name"] for e in _entries(_PACKAGES, DART_FORMAT)], ["app", "lib_a"]),
            expect_equal("format entry", _entries(_PACKAGES, DART_FORMAT)[0], {"languageVersion": "3.4", "name": "app", "packageUri": "lib/", "rootUri": "../"}),
            expect_equal("analyze maps externals under _external", [e["rootUri"] for e in _entries(_PACKAGES, DART_ANALYZE)], ["../", "../_external/dx_dart_deps+collection", "../_external/repo/sub", "../pkgs/a"]),
            expect_equal("missing language version is omitted", ["languageVersion" in e for e in _entries(_PACKAGES, DART_FORMAT) if e["name"] == "lib_a"], [False]),
            expect_equal("an unnamed package gets a name of its own", [e["name"] for e in _entries([_pkg("", "pkgs/b"), _pkg("lib_a", "pkgs/a")], DART_FORMAT)], ["lib_a", "dx_package_1"]),
            expect_equal("the first package at a root is listed", [e["name"] for e in _entries([_pkg("lib_a", "pkgs/a"), _pkg("lib_b", "pkgs/a")], DART_FORMAT)], ["lib_a"]),
            expect_equal("a stub names its own package, then the others sorted", _stubs([_LINTS, _pkg("", "pkgs/b")] + _PACKAGES + _PACKAGES)["pkgs/a/pubspec.yaml"].own_name_first.to_list(), ["lib_a", "app", "collection", "lints", "sub"]),
            expect_equal("the stub of an only package has no dependencies", _stubs([_pkg("app", "")])["pubspec.yaml"].own_name_first, None),
            expect_equal("a stub without a language version takes any Dart 3", _stubs(_PACKAGES)["pkgs/a/pubspec.yaml"].header, 'name: lib_a\nenvironment:\n  sdk: ">=3.0.0 <4.0.0"'),
            expect_equal("a stub takes the package language version", _stubs(_PACKAGES)["pubspec.yaml"].header, 'name: app\nenvironment:\n  sdk: "^3.4.0"'),
            expect_equal("stubs sit at in-repo roots", _stub_paths(_PACKAGES, ["pkgs/a/lib/a.dart"]), ["pubspec.yaml", "pkgs/a/pubspec.yaml"]),
            expect_equal("every root above a checked file gets a stub", _stub_paths([_pkg("outer", "pkgs/a"), _pkg("inner", "pkgs/a/inner")], ["pkgs/a/inner/lib/src/x.dart"]), ["pkgs/a/pubspec.yaml", "pkgs/a/inner/pubspec.yaml"]),
            expect_equal("a package that holds no checked file gets no stub", _stub_paths([_pkg("lib_a", "pkgs/a"), _pkg("lib_ab", "pkgs/ab"), _pkg("inner", "pkgs/a/inner")], ["pkgs/a/lib/a.dart"]), ["pkgs/a/pubspec.yaml"]),
            expect_equal("config packages join the analyze entries", [e["name"] for e in _entries(dart_merge_packages(_PACKAGES, [_LINTS, _pkg("app", "")]), DART_ANALYZE)], ["app", "collection", "lints", "sub", "lib_a"]),
        ],
    )
