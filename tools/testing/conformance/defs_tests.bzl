"""Tests for the conformance suite definitions."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":defs.bzl", "check_targets_error", "empty_error", "identical_error", "identical_targets", "quality_config")

visibility("private")

_QUALITY = {"clean": ":conformance", "lint_dirty": ":lint_dirty"}

def _checks():
    return [
        expect_equal("fixtures with check targets pass", check_targets_error(_QUALITY, {"clean": ["dx-has-checks"], "lint_dirty": ["dx-has-checks", "manual"]}, False), ""),
        expect_equal("fixtures without check targets pass while pending", check_targets_error(_QUALITY, {"clean": ["manual"], "lint_dirty": None}, True), ""),
        expect_equal("a clean fixture without check targets fails", check_targets_error(_QUALITY, {"clean": [], "lint_dirty": ["dx-has-checks"]}, False), "the clean fixture :conformance has no check targets; declare it with a macro that passes checks"),
        expect_equal("a clean fixture with check targets fails while pending", check_targets_error(_QUALITY, {"clean": ["dx-has-checks"], "lint_dirty": ["dx-has-checks"]}, True), "the clean fixture :conformance has check targets; remove checks_pending"),
        expect_equal("a clean fixture that turns off a check fails", check_targets_error(_QUALITY, {"clean": ["dx-has-checks", "no-lint"], "lint_dirty": ["dx-has-checks"]}, False), "remove the tag no-lint from the clean fixture :conformance; it turns off a check that the suite tests"),
        expect_equal("a clean fixture below the suite fails", check_targets_error(_QUALITY, {"clean": None, "lint_dirty": ["dx-has-checks"]}, False), "declare the clean fixture :conformance in this package, above the suite, which tests its check targets"),
        expect_equal("a dirty fixture below the suite fails", check_targets_error(_QUALITY, {"clean": ["dx-has-checks"], "lint_dirty": None}, False), "declare the lint_dirty fixture :lint_dirty in this package, above the suite, which tests its check targets"),
        expect_equal("a dirty fixture without check targets fails", check_targets_error(_QUALITY, {"clean": ["dx-has-checks"], "lint_dirty": []}, False), "the lint_dirty fixture :lint_dirty has no check targets; declare it with a macro that passes checks"),
        expect_equal("string config covers lint", quality_config("haskell", "lint"), "shared"),
        expect_equal("string config covers format", quality_config("haskell", "format"), "shared"),
        expect_equal("per-kind config sets lint", quality_config("scala", "lint"), "shared"),
        expect_equal("per-kind config defaults format", quality_config("scala", "format"), "default"),
        expect_equal("unlisted language uses default", quality_config("go", "lint"), "default"),
        expect_equal("identical_test builds the binary", identical_targets(":hello", {}, {}), [":hello"]),
        expect_equal("identical_test adds the targets of the suite", identical_targets(":hello", {"targets": [":lib"]}, {}), [":hello", ":lib"]),
        expect_equal("identical_test leaves out a binary that does not run", identical_targets(":conformance", {"targets": [":lib"]}, {"build_test": "no binary rule"}), [":lib"]),
        expect_equal("identical_test without a target fails", identical_error({}, [], True), "identical_test needs identical targets or a not_applicable entry"),
        expect_equal("identical_test without a target may be not applicable", identical_error({}, [], False), ""),
        expect_equal("identical_test with a target passes", identical_error({"compiles": ["Compile"]}, [":hello"], True), ""),
        expect_equal("identical_test may compile nothing for a reason", identical_error({"compiles_nothing": "scripts are links"}, [":hello"], True), ""),
        expect_equal("identical_test without a mnemonic or a reason fails", identical_error({}, [":hello"], True), "identical needs either the mnemonics in compiles or a compiles_nothing reason"),
        expect_equal("identical_test with a mnemonic and a reason fails", identical_error({"compiles": ["Compile"], "compiles_nothing": "scripts are links"}, [":hello"], True), "identical needs either the mnemonics in compiles or a compiles_nothing reason"),
        expect_equal("empty_test without a subject fails", empty_error({}, True), "empty_test needs an empty subject, or a pending or not_applicable entry"),
        expect_equal("empty_test with only a text fails", empty_error({"text": "no tests"}, True), "empty_test needs an empty subject, or a pending or not_applicable entry"),
        expect_equal("empty_test without a subject may be pending or not applicable", empty_error({}, False), ""),
        expect_equal("empty_test with a subject passes", empty_error({"subject": ":empty"}, True), ""),
        expect_equal("a subject of a pending empty_test fails", empty_error({"subject": ":empty"}, False), "empty is set but empty_test is pending or not applicable"),
        expect_equal("an unknown empty key fails", empty_error({"target": ":empty"}, True), "empty has unknown key \"target\""),
        expect_equal("an unknown identical key fails", identical_error({"tool": []}, [":hello"], True), "identical has unknown key \"tool\""),
    ]

def conformance_defs_tests(name, size):
    """Declares the conformance defs tests."""
    starlark_test(name = name, size = size, mode = "load", checks = _checks())
