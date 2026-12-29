"""The rego_version attribute."""

visibility("private")

REGO_VERSION_ATTR = attr.int(
    default = 1,
    values = [0, 1],
    doc = "Rego version of srcs: 1, or 0 for policies written for OPA 0.x.",
)

def rego_version_of(ctx, info):
    """Returns the Rego version of a target, failing on a v0 dependency of a v1 target.

    Args:
      ctx: the rule context, with deps and rego_version attributes.
      info: the provider of the dependencies.

    Returns:
      0 or 1.
    """
    version = ctx.attr.rego_version
    for dep in ctx.attr.deps:
        if dep[info].rego_version < version:
            fail("{}: {} has rego_version = 0, so this target needs rego_version = 0 too.".format(ctx.label, dep.label))
    return version
