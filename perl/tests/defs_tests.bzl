"""Wrapper conformance tests for Perl."""

load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core/testing:defs.bzl", "expect_equal")
load("//perl/private:defs.bzl", "PERL_QUALITY_TOOLS")

visibility("private")

def perl_wrapper_contract_tests(name):
    """Declares the Perl wrapper contract tests."""
    dx_wrapper_contract_tests(
        name = name,
        size = "small",
        extra_checks = [
            expect_equal(
                "wrappers carry perlcritic and perltidy",
                sorted(PERL_QUALITY_TOOLS.keys()),
                [
                    "perlcritic",
                    "perltidy",
                ],
            ),
        ],
        file_classes = ["perl"],
    )
