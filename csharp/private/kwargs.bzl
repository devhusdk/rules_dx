"""Attributes the C# macros forward to the rules they wrap."""

visibility(["//csharp/tests"])

def csharp_tfm_forward_kwargs(name, kwargs):
    """Returns the forwarder kwargs that fan Roslyn out over every declared target framework."""
    frameworks = kwargs.get("target_frameworks", None)
    if type(frameworks) != "list" or len(frameworks) < 2:
        return {}
    return {
        "dx_target_frameworks": frameworks,
        "dx_tfm_variants": ":" + name + "_upstream",
    }
