"""The Qt platform an executable or bundle builds for."""

load("//core:platform.bzl", "single_platform_error")
load("//core:platform_key.bzl", "platform_constraints")
load("//qt/private/toolchain:pins.bzl", "CELLS")
load("//qt/private/toolchain:repos.bzl", "qualified_cells")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM")

visibility("public")

_COMPILER = str(Label("//cc:compiler"))

_FEATURES = "//command_line_option:features"

_NO_STATIC_RUNTIMES = "-static_link_cpp_runtimes"

_PLATFORMS = "//command_line_option:platforms"

_HOST_PLATFORM = "//command_line_option:host_platform"

_HOST_CELL = str(Label("@qt_host//:cell"))

_SHARED_PLATFORM_CELLS = ["macos_arm64"]

_HOST_BUILD_PLATFORMS = [str(Label(p)) for p in [HOST_PLATFORM, "@bazel_tools//tools:host_platform"]]

QT_PLATFORMS = {
    cell: str(Label("//tools/platforms:" + cell if cell in _SHARED_PLATFORM_CELLS else "//qt:qt_" + cell))
    for cell in qualified_cells()
}

QT_MSVC_PLATFORM_FLAGS = ["--{}=msvc".format(_COMPILER)]

_PLATFORM_COMPILERS = {QT_PLATFORMS[cell]: CELLS[cell].layout.compiler for cell in QT_PLATFORMS}

def qt_host_cell(constraints):
    """Returns the qualified Qt cell of a host with constraints, or ""."""
    host = [str(Label(constraint)) for constraint in constraints]
    cells = [cell for cell in sorted(QT_PLATFORMS) if all([str(Label(constraint)) in host for constraint in platform_constraints(cell)])]
    return cells[0] if cells else ""

def qt_platforms(attr, current, host_platform, host_cell):
    """Returns attr.platforms, the Qt platform of host_cell when current is host_platform or the host, or [] to keep current."""
    chosen = [str(p) for p in (getattr(attr, "platforms", None) or [])]
    if chosen:
        return chosen
    if host_cell and len(current) == 1 and str(current[0]) in _HOST_BUILD_PLATFORMS + [str(host_platform)]:
        return [QT_PLATFORMS[host_cell]]
    return []

def qt_platform_settings(settings, platforms):
    """Returns the compiler a Qt platform in platforms builds with, and the features with libstdc++ runtime linking restored."""
    compiler = _PLATFORM_COMPILERS.get(platforms[0], "") if platforms else ""
    return {
        _COMPILER: compiler or settings[_COMPILER],
        _FEATURES: [f for f in settings[_FEATURES] if f != _NO_STATIC_RUNTIMES],
    }

def _qt_platform_transition_impl(settings, attr):
    chosen = qt_platforms(attr, settings[_PLATFORMS], settings[_HOST_PLATFORM], settings[_HOST_CELL])
    if chosen:
        error = single_platform_error("qt", chosen)
        if error:
            fail(error)
    out = qt_platform_settings(settings, chosen)
    out[_PLATFORMS] = chosen or settings[_PLATFORMS]
    return out

QT_PLATFORM_TRANSITION = transition(
    implementation = _qt_platform_transition_impl,
    inputs = [_PLATFORMS, _HOST_PLATFORM, _COMPILER, _FEATURES, _HOST_CELL],
    outputs = [_PLATFORMS, _COMPILER, _FEATURES],
)

QT_PLATFORMS_ATTR = {
    "platforms": attr.string_list(
        doc = "Platform label to build for. Defaults to the Qt platform of the host on a host build, else the current target platform.",
    ),
}
