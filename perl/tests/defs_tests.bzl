"""Wrapper conformance tests for Perl."""

load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core:entry.bzl", "dx_entry_quality_srcs")
load("//core:wrapper.bzl", "dx_language_kwargs")
load("//core/private/testing:defs.bzl", "expect_equal")
load("//perl/private:defs.bzl", "PERL_DEFERRED_SKIP_TAGS", "PERL_QUALITY_TOOLS")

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
            expect_equal(
                "main leads the owned sources",
                dx_entry_quality_srcs(
                    "main.pl",
                    ["Util.pm"],
                ),
                [
                    "main.pl",
                    "Util.pm",
                ],
            ),
            expect_equal(
                "main listed in srcs is owned once",
                dx_entry_quality_srcs(
                    "main.pl",
                    [
                        "main.pl",
                        "Util.pm",
                    ],
                ),
                [
                    "main.pl",
                    "Util.pm",
                ],
            ),
            expect_equal(
                "no main and no srcs owns nothing",
                dx_entry_quality_srcs(None, None),
                [],
            ),
            expect_equal(
                "perl rules add no-typecheck once",
                dx_language_kwargs(
                    {"tags": [
                        "cpu:4",
                        "no-typecheck",
                    ]},
                    PERL_DEFERRED_SKIP_TAGS,
                )["tags"],
                [
                    "cpu:4",
                    "no-typecheck",
                ],
            ),
            expect_equal(
                "perl rules add no-typecheck to untagged targets",
                dx_language_kwargs({}, PERL_DEFERRED_SKIP_TAGS)["tags"],
                ["no-typecheck"],
            ),
        ],
        file_classes = ["perl"],
    )
