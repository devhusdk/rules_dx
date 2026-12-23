"""Analysis test that a rule's platform transition changes the configuration of its dependency."""

load("//core:platform_key.bzl", "target_has")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility(["//android/tests", "//apple/tests", "//rust/tests", "//swift/tests"])

_ConstraintsSeenInfo = provider(
    doc = "Constraint values the target platform of one configuration holds.",
    fields = {"names": "Names of the held constraint values, in attr order."},
)

def _constraint_probe_impl(ctx):
    names = [
        c.label.name
        for c in ctx.attr.constraints
        if target_has(ctx, c)
    ]
    return [_ConstraintsSeenInfo(names = names)]

constraint_probe = rule(
    implementation = _constraint_probe_impl,
    doc = "Reports which of its constraint values the target platform holds.",
    attrs = {
        "constraints": attr.label_list(
            doc = "Constraint values to look for.",
            providers = [platform_common.ConstraintValueInfo],
        ),
    },
)

def _platform_config_subject_impl(ctx):
    seen = sorted([",".join(probe[_ConstraintsSeenInfo].names) for probe in ctx.attr.probe])
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {"configurations": ";".join(seen)}),
    ]

def platform_config_subject_rule(cfg, attrs = {}):
    """Returns a subject rule that builds its probe through cfg and reports each configuration."""
    return rule(
        implementation = _platform_config_subject_impl,
        doc = "Reports the constraint values of each configuration cfg builds the probe in.",
        attrs = attrs | {
            "probe": attr.label(cfg = cfg, mandatory = True, providers = [_ConstraintsSeenInfo], doc = "Constraint probe built in each configuration cfg makes."),
        },
    )

def platform_config_test(name, size, subject_rule, constraints, subjects):
    """Builds one subject per suffix in subjects, a dict of (subject_rule kwargs, expected configurations), and checks them."""
    constraint_probe(
        name = name + "_probe",
        constraints = constraints,
        testonly = True,
    )
    blocks = []
    for suffix in sorted(subjects.keys()):
        kwargs, expected = subjects[suffix]
        subject = name + "_" + suffix
        subject_rule(
            name = subject,
            probe = ":" + name + "_probe",
            testonly = True,
            **kwargs,
        )
        label = "//" + native.package_name() + ":" + subject
        blocks.append("""subject {l}
field configurations={e}""".format(l = label, e = expected))
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":" + name + "_" + suffix for suffix in sorted(subjects.keys())],
        expected_observations = "\n".join(blocks),
    )
