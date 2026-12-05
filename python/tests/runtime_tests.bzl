"""Python runtime ownership gate for the coherent setup keep review."""

load("//core/modules:python.bzl", _MOD_ASPECT_PY = "RULES_PY_VERSION", _MOD_PY_VERSION = "PYTHON_VERSION", _MOD_RULES_PY = "RULES_PYTHON_VERSION")
load("//core/modules:versions.bzl", _ASPECT_PY = "RULES_PY_VERSION", _PY = "PYTHON_VERSION", _RULES_PY = "RULES_PYTHON_VERSION")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

def python_runtime_unit_tests(name):
    """Instantiates the Python runtime ownership keep checks."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "python module follows canonical aspect pin",
                _MOD_ASPECT_PY,
                _ASPECT_PY,
            ),
            expect_equal(
                "python module follows canonical rules pin",
                _MOD_RULES_PY,
                _RULES_PY,
            ),
            expect_equal(
                "python module follows canonical interpreter",
                _MOD_PY_VERSION,
                _PY,
            ),
        ],
    )
