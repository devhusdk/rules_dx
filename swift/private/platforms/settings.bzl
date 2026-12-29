"""Linux platforms Swift targets build for."""

visibility("public")

_PLATFORMS = "//command_line_option:platforms"

_IS_EXEC = "//command_line_option:is exec configuration"

SWIFT_PLATFORM_ATTRS = {
    "swift_platforms": attr.string_list(
        doc = "Label of the platform the Swift toolchain builds for, set by the macro. Empty uses the current target platform.",
    ),
}

def _swift_program_platforms(settings, attr):
    return {_PLATFORMS: (settings[_IS_EXEC] and attr.swift_platforms) or settings[_PLATFORMS]}

swift_program_transition = transition(
    implementation = _swift_program_platforms,
    inputs = [_PLATFORMS, _IS_EXEC],
    outputs = [_PLATFORMS],
)

def swift_linux_platforms():
    """Returns the Linux platform for the current target cpu, or no platform elsewhere."""
    return select({
        Label("//swift/private/platforms:is_linux_aarch64"): [str(Label("//swift/private/platforms:linux_aarch64"))],
        Label("//swift/private/platforms:is_linux_x86_64"): [str(Label("//swift/private/platforms:linux_x86_64"))],
        "//conditions:default": [],
    })

def swift_program_initializer(swift_platforms = None, **kwargs):
    """Returns the attributes of a rules_swift program, which builds for the Swift platform as a tool unless swift_platforms is given."""
    return kwargs | {"swift_platforms": swift_linux_platforms() if swift_platforms == None else swift_platforms}
