"""The policy macro generated .dx/config/BUILD.bazel files call."""

load("//core/quality:policy.bzl", "CAPABILITIES", "quality_family", "workspace_policy")
load("//core/quality/private:native_config_impl.bzl", "base_dirs")

_SPEC_KEYS = CAPABILITIES + ["disabled"]

def generated_families_error(name, families):
    """Returns an error for a family spec with an unknown key, or ""."""
    for family_id in sorted(families.keys()):
        for key in sorted(families[family_id].keys()):
            if key not in _SPEC_KEYS:
                return "dx_generated_policy (%s): family '%s' has unknown key '%s'; use one of %s" % (
                    name,
                    family_id,
                    key,
                    ", ".join(_SPEC_KEYS),
                )
    return ""

def dx_generated_policy(name, families = None, defaults = True, disabled = [], configs = [], visibility = None):
    """Declares a workspace policy whose unbound tools run on the config rules_dx ships."""
    if not defaults and families == None:
        fail("dx_generated_policy (%s): defaults = False needs families" % name)
    if not defaults and disabled:
        fail("dx_generated_policy (%s): disabled needs defaults = True" % name)
    extends = Label("//config:default_workspace_policy") if defaults else None
    family_labels = []
    if families != None:
        error = generated_families_error(name, families)
        if error:
            fail(error)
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
        bases = [Label("//core/quality/configs/%s:config" % directory) for _, directory in sorted(base_dirs().items())],
        configs = configs,
        disabled = disabled,
        extends = extends,
        families = family_labels,
        visibility = visibility,
    )
