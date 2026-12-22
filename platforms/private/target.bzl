"""The attributes a wrapper macro sets so its target builds for its platforms list."""

load("//core:platform.bzl", "PLATFORM_LABELS", "package_relative_label")
load(":names.bzl", "PLATFORMS", "full_name", "is_label", "platforms_error")
load(":select.bzl", "config_label", "os_label")

visibility(["//apple/private/...", "//core/...", "//flutter/private", "//platforms/..."])

def move_error(platforms):
    """Returns why a target cannot build for a platforms list, or "" when it can."""
    if type(platforms) not in ["list", "tuple"]:
        return "platforms takes a list of platform names, not a " + type(platforms)
    error = platforms_error(platforms)
    if error:
        return error
    target = platforms[0] if is_label(platforms[0]) else full_name(platforms[0], platforms)
    if not is_label(target) and target not in PLATFORM_LABELS:
        return "rules_dx cannot build for {}: use one of {}".format(target, ", ".join(sorted(PLATFORM_LABELS)))
    return ""

def platforms_kwargs(platforms):
    """Returns the forwarder kwargs that move a target to the first of its platforms when it builds for none of them."""
    if not platforms:
        return {}
    error = move_error(platforms)
    if error:
        fail(error)
    entries = [str(package_relative_label(entry)) if is_label(entry) else entry for entry in platforms]
    target = entries[0] if is_label(entries[0]) else str(PLATFORM_LABELS[full_name(entries[0], entries)])
    arms = {
        config_label(entry) if entry in PLATFORMS else os_label(entry): ""
        for entry in entries
        if not is_label(entry)
    }
    return {
        "platforms": entries,
        "platforms_move_to": select(arms | {"//conditions:default": target}) if arms else target,
    }
