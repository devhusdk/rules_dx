"""The fake Windows Swift toolchain, both as an exec toolchain and as tests name it for their target configuration only."""

visibility(["//core/tests/target_toolchains"])

def windows_swift_toolchain(name, declare = native.toolchain):
    """Declares the fake Windows Swift toolchain with declare, a toolchain macro."""
    declare(
        name = name,
        testonly = True,
        # Why: a fake of the Windows toolchain.
        target_compatible_with = [Label("@platforms//os:windows")],
        toolchain = Label(":swift_toolchain_windows"),
        toolchain_type = Label("@rules_swift//toolchains:toolchain_type"),
    )
