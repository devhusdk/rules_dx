"""Checks that attributes set on a fuzz or bench macro land on the target dx runs."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("public")

def dx_runner_attr_test(name, runner, expected, size = "small"):
    """Compares runner attributes with the expected ones."""
    rule = native.existing_rule(runner)
    if rule == None:
        fail("dx_runner_attr_test: %s is not declared before this call" % runner)
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal("%s %s" % (runner, attr), rule.get(attr), value)
            for attr, value in sorted(expected.items())
        ],
    )

def dx_sized_bench_test(name, bench, args = [], tags = [], **kwargs):
    """Declares a large long-timeout bench and checks the attributes dx runs it with."""
    bench(
        name = name,
        size = "large",
        timeout = "long",
        args = args,
        tags = tags,
        **kwargs
    )
    dx_runner_attr_test(
        name = name + "_attrs",
        expected = {
            "args": ["$(rootpath :%s_bin)" % name] + args,
            "size": "large",
            "tags": tags + ["resources:memory:2048"],
            "test_cpu": 2,
            "timeout": "long",
        },
        runner = name,
    )
