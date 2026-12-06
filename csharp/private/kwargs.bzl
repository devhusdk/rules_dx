"""Attributes the C# macros default and forward to the rules they wrap."""

load("//core:wrapper.bzl", "dx_setdefaults", "dx_warnings_as_errors")

def csharp_tfm_with_defaults(kwargs):
    """Returns kwargs defaulting target_frameworks."""
    rest, warning_flags = dx_warnings_as_errors(kwargs, True, False)
    return dx_setdefaults(rest, {"target_frameworks": ["net10.0"], "nullable": "enable", "warning_level": 9999, "treat_warnings_as_errors": warning_flags})

def csharp_tfm_forward_kwargs(name, kwargs):
    """Returns the forwarder kwargs that fan Roslyn out over every declared target framework."""
    frameworks = kwargs.get("target_frameworks", None)
    if type(frameworks) != "list" or len(frameworks) < 2:
        return {}
    return {
        "dx_target_frameworks": frameworks,
        "dx_tfm_variants": ":" + name + "_upstream",
    }
