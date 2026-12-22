"""Unit test that every quality class has a tool."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY")

visibility(["//core/quality/tests"])

def parity_unit_tests(name):
    """Declares the unit test."""
    backed = [class_id for capabilities in REAL_ADAPTERS.values() for classes in capabilities.values() for class_id in classes]
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "no classified class lacks an adapter",
                [class_id for class_id in REAL_CLASS_TO_FAMILY if class_id not in backed],
                [],
            ),
        ],
    )
