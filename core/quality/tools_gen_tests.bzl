"""Unit tests for the generated config table paths."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load(":tools_gen.bzl", "configs_prefix")

visibility(["//core/quality/tests"])

def tools_gen_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "main repo reaches the execroot sources",
                configs_prefix("", "cli/generate"),
                "../../../../../core/quality/configs/",
            ),
            expect_equal(
                "module repo reaches its external sources",
                configs_prefix("external/rules_dx+", "cli/generate"),
                "../../../../../../../external/rules_dx+/core/quality/configs/",
            ),
        ],
    )
