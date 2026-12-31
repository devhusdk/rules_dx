"""Keyword-argument defaults shared by the typescript wrappers."""

load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:resources.bzl", "dx_without_cpu_tags", "dx_without_resource_tags")

visibility(["//..."])

def typescript_inner_kwargs(kwargs, test = False):
    """Returns the target_compatible_with and tags kwargs for inner targets, the tags without cpu reservations or, for a test, without any."""
    out = dx_pick_kwargs(kwargs, ("tags", "target_compatible_with"))
    if "tags" in out:
        out["tags"] = dx_without_resource_tags(out["tags"]) if test else dx_without_cpu_tags(out["tags"])
    return out
