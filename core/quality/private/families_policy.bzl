"""Declares a workspace policy from a dict of families."""

load("//core/quality:policy.bzl", "CAPABILITIES", "quality_family", "workspace_policy")

visibility(["//config", "//core/quality/..."])

_SPEC_KEYS = CAPABILITIES + ["disabled"]

def families_error(name, families):
    """Returns an error for a family spec with an unknown key, or ""."""
    for family_id in sorted(families.keys()):
        for key in sorted(families[family_id].keys()):
            if key not in _SPEC_KEYS:
                return "families_policy (%s): family '%s' has unknown key '%s'; use one of %s" % (
                    name,
                    family_id,
                    key,
                    ", ".join(_SPEC_KEYS),
                )
    return ""

def families_policy(name, families, configs = [], overrides = None, visibility = None):
    """Declares a workspace policy whose unbound tools run on the config rules_dx ships."""
    error = families_error(name, families)
    if error:
        fail(error)
    family_labels = []
    for family_id in sorted(families.keys()):
        family_name = "%s_%s" % (name, family_id)
        quality_family(
            name = family_name,
            family_id = family_id,
            **families[family_id]
        )
        family_labels.append(":" + family_name)

    workspace_policy(
        name = name,
        configs = configs,
        families = family_labels,
        overrides = overrides,
        shipped_bases = True,
        visibility = visibility,
    )
