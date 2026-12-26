"""A rule that supplies make variables to the targets under test."""

visibility(["//core/tests", "//zig/tests/fixtures/hello"])

def _make_variables_impl(ctx):
    return [platform_common.TemplateVariableInfo(ctx.attr.variables)]

make_variables = rule(
    implementation = _make_variables_impl,
    doc = "Supplies make variables to a target through its toolchains attribute.",
    attrs = {"variables": attr.string_dict(doc = "Make variable names and values.")},
)
