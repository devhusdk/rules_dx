"""Parity gate unit tests."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load(":parity.bzl", "unbacked_classes", "unclassified_adapter_classes")

visibility(["//core/quality/tests"])

def parity_unit_tests(name):
    """Declares the parity gate unit test."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "no adapter class is unclassified",
                unclassified_adapter_classes(),
                [],
            ),
            expect_equal(
                "no classified class lacks an adapter",
                unbacked_classes(),
                [],
            ),
        ],
    )
