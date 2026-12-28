"""Keyword-argument defaults shared by the typescript wrappers."""

load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:resources.bzl", "dx_without_cpu_tags")

visibility(["//..."])

def typescript_inner_kwargs(kwargs):
    """Returns the tags minus cpu reservations and the target_compatible_with kwargs for inner targets."""
    out = dx_pick_kwargs(kwargs, ("tags", "target_compatible_with"))
    if "tags" in out:
        out["tags"] = dx_without_cpu_tags(out["tags"])
    return out
