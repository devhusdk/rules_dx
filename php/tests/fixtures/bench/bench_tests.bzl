"""Load-time checks for php benchmark targets."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

def php_runner_attr_test(name, runner, expected):
    """Compares attributes of `runner`, declared earlier in this package, with `expected`."""
    rule = native.existing_rule(runner)
    if rule == None:
        fail("php_runner_attr_test: %s is not declared before this call" % runner)
    starlark_test(
        name = name,
        mode = "load",
        size = "small",
        checks = [
            expect_equal("%s %s" % (runner, attr), rule.get(attr), value)
            for attr, value in sorted(expected.items())
        ],
    )
