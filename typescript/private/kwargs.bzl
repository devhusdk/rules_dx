"""Keyword-argument defaults shared by the typescript wrappers."""

load("//core:resources.bzl", "dx_without_cpu_tags")
load("//core:wrapper.bzl", "dx_pick_kwargs")

visibility(["//..."])

def typescript_inner_kwargs(kwargs):
    """Returns the tags minus cpu reservations and the target_compatible_with kwargs for inner targets."""
    out = dx_pick_kwargs(kwargs, ("tags", "target_compatible_with"))
    if "tags" in out:
        out["tags"] = dx_without_cpu_tags(out["tags"])
    return out

def typescript_forward_kwargs(scoped):
    """Returns the kwargs the public typescript_library forwarder keeps."""
    return dx_pick_kwargs(scoped, ("aspect_hints", "hdrs", "tags", "testonly", "target_compatible_with"))
