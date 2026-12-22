"""The Qt platform an executable or bundle builds for."""

load("//core:platform.bzl", "HOST_BUILD_SETTINGS", "host_build", "platform_labels", "single_platform_error")
load("//core:platform_key.bzl", "platform_constraints")
load("//qt/private/toolchain:pins.bzl", "CELLS")
load("//qt/private/toolchain:repos.bzl", "qualified_cells")

visibility("public")

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

_FEATURES = "//command_line_option:features"

_NO_STATIC_RUNTIMES = "-static_link_cpp_runtimes"

_PLATFORMS = "//command_line_option:platforms"

_HOST_CELL = str(Label("@qt_host//:cell"))

_SHARED_PLATFORM_CELLS = ["macos_arm64"]

QT_PLATFORMS = {
    cell: str(Label("//tools/platforms:" + cell if cell in _SHARED_PLATFORM_CELLS else "//qt:qt_" + cell))
    for cell in qualified_cells()
}

QT_MSVC_PLATFORM_FLAGS = ["--{}=msvc".format(_TARGET_COMPILER)]

_PLATFORM_COMPILERS = {QT_PLATFORMS[cell]: CELLS[cell].layout.compiler for cell in QT_PLATFORMS}

def qt_platform_labels(platforms):
    """Returns the platform labels a Qt macro's platforms list names, using the Qt platform of a name that has one."""
    return [QT_PLATFORMS.get(platform) or str(platform_labels([platform])[0]) for platform in platforms]

def qt_host_cell(constraints):
    """Returns the qualified Qt cell of a host with constraints, or ""."""
    host = [str(Label(constraint)) for constraint in constraints]
    cells = [cell for cell in sorted(QT_PLATFORMS) if all([str(Label(constraint)) in host for constraint in platform_constraints(cell)])]
    return cells[0] if cells else ""

def qt_platforms(attr, is_host_build, host_cell):
    """Returns attr.platforms, the Qt platform of host_cell on a host build, or [] to keep the current platform."""
    chosen = [str(p) for p in (getattr(attr, "platforms", None) or [])]
    if chosen:
        return chosen
    if host_cell and is_host_build:
        return [QT_PLATFORMS[host_cell]]
    return []

def qt_platform_settings(settings, platforms):
    """Returns the compiler a Qt platform in platforms builds with, and the features with libstdc++ runtime linking restored."""
    compiler = _PLATFORM_COMPILERS.get(platforms[0], "") if platforms else ""
    return {
        _TARGET_COMPILER: compiler or settings[_TARGET_COMPILER],
        _FEATURES: [f for f in settings[_FEATURES] if f != _NO_STATIC_RUNTIMES],
    }

def _qt_platform_transition_impl(settings, attr):
    chosen = qt_platforms(attr, host_build(settings), settings[_HOST_CELL])
    if chosen:
        error = single_platform_error("qt", chosen)
        if error:
            fail(error)
    out = qt_platform_settings(settings, chosen)
    out[_PLATFORMS] = chosen or settings[_PLATFORMS]
    return out

QT_PLATFORM_TRANSITION = transition(
    implementation = _qt_platform_transition_impl,
    inputs = HOST_BUILD_SETTINGS + [_TARGET_COMPILER, _FEATURES, _HOST_CELL],
    outputs = [_PLATFORMS, _TARGET_COMPILER, _FEATURES],
)

QT_PLATFORMS_ATTR = {
    "platforms": attr.string_list(
        doc = "Label of the one platform to build for. Defaults to the Qt platform of the host on a host build, else the current target platform.",
    ),
}
