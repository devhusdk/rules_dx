"""An aspect that collects the labels a target reaches, for tests of what a build loads."""

visibility(["//core/...", "//tools/testing/..."])

def dep_targets(value):
    """Returns the targets in the value of a rule attribute."""
    if type(value) == "dict":
        value = value.keys() + value.values()
    return [item for item in (value if type(value) == "list" else [value]) if type(item) == "Target"]

def rule_deps(ctx):
    """Returns the targets in the attributes of the rule that an aspect visits."""
    return [dep for name in dir(ctx.rule.attr) for dep in dep_targets(getattr(ctx.rule.attr, name))]

ReachedLabelsInfo = provider(
    doc = "What a target and the targets below it reach.",
    fields = {"labels": "The labels of the targets, with every alias resolved."},
)

def _reached_labels_impl(_target, ctx):
    deps = rule_deps(ctx)
    return [ReachedLabelsInfo(labels = depset(
        [dep.label for dep in deps],
        transitive = [dep[ReachedLabelsInfo].labels for dep in deps if ReachedLabelsInfo in dep],
    ))]

reached_labels_aspect = aspect(
    implementation = _reached_labels_impl,
    doc = "Collects the labels that a target reaches.",
    attr_aspects = ["*"],
    required_aspect_providers = [[]],
)
