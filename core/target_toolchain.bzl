"""Toolchains a transition selects for its target configuration only, so exec tools keep the shared exec configuration; //core/tests/target_toolchains declares them."""

visibility(["//cc/private/toolchain", "//cc/tests", "//core/quality", "//core/tests", "//core/tests/target_toolchains", "//rust/tests", "//swift/tests/fixtures/windows_linker_inputs", "//zig/tests"])

TARGET_TOOLCHAINS = str(Label("//config:target_toolchains"))

def target_toolchains(first, current = []):
    """Returns the target_toolchains value that names first, then each entry of current that first does not already hold."""
    toolchains = [str(Label(t)) for t in first]
    for t in current:
        if t not in toolchains:
            toolchains.append(t)
    return toolchains
