"""Toolchains a transition selects for its target configuration only, so exec tools keep the shared exec configuration."""

TARGET_TOOLCHAINS = str(Label("//config:target_toolchains"))

def target_toolchains(first, current = []):
    """Returns the target_toolchains value that names first, then each entry of current that first does not already hold."""
    toolchains = [str(Label(t)) for t in first]
    for t in current:
        if t not in toolchains:
            toolchains.append(t)
    return toolchains

def target_toolchain(name, target_settings = [], **kwargs):
    """Declares a registered toolchain that resolves only where target_toolchains names it."""
    native.config_setting(
        name = name + "_named",
        flag_values = {TARGET_TOOLCHAINS: str(native.package_relative_label(name))},
        visibility = ["//visibility:private"],
    )
    native.toolchain(
        name = name,
        target_settings = [":" + name + "_named"] + target_settings,
        **kwargs
    )
