"""Tests that every public Qt macro declares check targets that run the tools of its sources."""

load("//core/testing:check_targets.bzl", "check_results_tests", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//qt:defs.bzl", "qt_cc_binary", "qt_cc_library", "qt_cc_test", "qt_qml_module")
load(":platform_check.bzl", "platform_check")

visibility(["//qt/tests/fixtures/checks"])

_SCRIPT_SHARDS = {"format": ["biome", "cc"], "lint": ["biome", "cc", "eslint", "text"]}

_SHARDS = {"format": ["cc"], "lint": ["cc", "text"], "typecheck": ["cc"]}

def _on_qt_platform(target):
    """Declares each check target of the target again for the Qt platform of the host, and returns the owner name of those."""
    owner = target + "_on_qt"
    for kind in declared_check_kinds(target):
        platform_check(name = owner + "." + kind, check = ":" + target + "." + kind, tags = ["manual"], testonly = True)
    return owner

def qt_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    deps = [":" + library]
    qt_cc_library(name = library, srcs = ["twice.cc"], hdrs = ["twice.h"])
    qt_cc_library(name = name + "_no_lint", srcs = ["twice.cc"], hdrs = ["twice.h"], tags = ["negative-fixture", "no-lint"])
    qt_qml_module(name = name + "_qml", qml_srcs = ["Page.qml"], uri = "Checks.Page")
    qt_qml_module(name = name + "_mixed", srcs = ["twice.cc"], hdrs = ["twice.h"], qml_srcs = ["Page.qml"], uri = "Checks.Mixed")
    qt_qml_module(name = name + "_script", qml_srcs = ["Page.qml", "greet.mjs", "library.js", "pages.js"], uri = "Checks.Script")
    qt_cc_binary(name = name + "_binary", srcs = ["main.cc"], deps = deps)
    qt_cc_test(name = name + "_unit", srcs = ["twice_test.cc"], moc_hdrs = ["twice_test.h"], deps = deps)

    tests = []
    for target in [name + "_binary", name + "_unit"]:
        tests += check_results_tests(name = target, families = _SHARDS)
    mixed = _on_qt_platform(name + "_mixed")
    script = _on_qt_platform(name + "_script")
    for target, owner, families in [
        (library, _on_qt_platform(library), _SHARDS),
        (name + "_mixed", mixed, _SHARDS),
        (name + "_script", script, _SCRIPT_SHARDS),
        (name + "_qml", _on_qt_platform(name + "_qml"), {"lint": ["cc", "text"]}),
    ]:
        tests += check_results_tests(name = target, families = families, owner = owner, target = target)
    tests += check_tools_tests(name = name + "_mixed", owner = mixed, only_classes = ["c", "cpp", "qml"])
    tests += check_tools_tests(name = name + "_script", owner = script, only_classes = ["c", "cpp", "javascript", "qml"])
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
            expect_equal("the private upstream has no check targets", declared_check_kinds(library + "_upstream"), []),
        ],
    )
    native.test_suite(name = name, tests = tests)
