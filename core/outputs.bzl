"""Kwargs and tags of the targets that wrappers declare next to their own."""

load("//core/quality:pipeline.bzl", "HAS_CHECKS_TAG")

visibility("public")

DX_UPSTREAM_TAG = "manual"

DX_CHECK_OWN_TAGS = [DX_UPSTREAM_TAG, HAS_CHECKS_TAG, "dx-manual-owner"]

def dx_pick_kwargs(kwargs, keys):
    """Returns the entries of kwargs at keys that are not None."""
    return {key: kwargs[key] for key in keys if kwargs.get(key) != None}

def dx_output_tags(kind, owner_tags):
    """Returns the tags of an output target, or None when the owner has the tag no-<kind>. They make it manual, dx leaves it out of every scope as it does a check target, and dx-output says that no command selects it."""
    if "no-" + kind in (owner_tags or []):
        return None
    return [tag for tag in owner_tags or [] if tag not in DX_CHECK_OWN_TAGS] + [DX_UPSTREAM_TAG, "dx-check", "dx-output"]
