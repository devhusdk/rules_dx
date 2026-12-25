"""The api_compat and api_baseline attributes every library deploy rule shares."""

visibility("private")

API_COMPAT_ATTRS = {
    "api_baseline": attr.string(
        doc = "Where the earlier version comes from: registry or git.",
        values = ["registry", "git"],
        default = "registry",
    ),
    "api_compat": attr.string(
        doc = "What a breaking public API change without a major bump does: off, warn or fail.",
        values = ["off", "warn", "fail"],
        default = "fail",
    ),
}

def api_compat_error(rule, api_compat, api_baseline):
    """Validates one api_compat and api_baseline pair. api_baseline is None when unset."""
    if api_compat not in ["off", "warn", "fail"]:
        return rule + ": invalid api_compat '" + str(api_compat) + "': want 'off', 'warn' or 'fail'"
    if api_baseline == None:
        return ""
    if api_compat == "off":
        return rule + ": api_baseline has no effect with api_compat = \"off\"; remove it"
    if api_baseline not in ["registry", "git"]:
        return rule + ": invalid api_baseline '" + str(api_baseline) + "': want 'registry' or 'git'"
    return ""
