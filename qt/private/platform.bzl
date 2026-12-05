"""The Qt platform an executable or bundle builds for."""

load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("//core:platform.bzl", "platforms_transition")
load("//core:platform_key.bzl", "platform_constraints")
load("//qt/private/toolchain:pins.bzl", "CELLS")
load("//qt/private/toolchain:repos.bzl", "qualified_cells")

_COMPILER = str(Label("//cc:compiler"))

_FEATURES = "//command_line_option:features"

_NO_STATIC_RUNTIMES = "-static_link_cpp_runtimes"

_HOST_PLATFORMS = [
    str(Label("@bazel_tools//tools:host_platform")),
    str(Label("@platforms//host")),
]

QT_PLATFORMS = {cell: str(Label("//qt:" + cell)) for cell in qualified_cells()}

QT_MSVC_PLATFORM_FLAGS = ["--{}=msvc".format(_COMPILER)]

_PLATFORM_COMPILERS = {QT_PLATFORMS[cell]: CELLS[cell].layout.compiler for cell in QT_PLATFORMS}

def qt_host_cell(constraints):
    """Returns the qualified Qt cell of a host with constraints, or ""."""
    host = [str(Label(constraint)) for constraint in constraints]
    cells = [cell for cell in sorted(QT_PLATFORMS) if all([str(Label(constraint)) in host for constraint in platform_constraints(cell)])]
    return cells[0] if cells else ""

_HOST_CELL = qt_host_cell(HOST_CONSTRAINTS)

def qt_platforms(attr, current):
    """Returns attr.platforms, the Qt platform of the host on a host build, or [] to keep current."""
    chosen = [str(p) for p in (getattr(attr, "platforms", None) or [])]
    if chosen:
        return chosen
    if _HOST_CELL and [str(p) for p in current] in [[host] for host in _HOST_PLATFORMS]:
        return [QT_PLATFORMS[_HOST_CELL]]
    return []

def qt_platform_settings(settings, platforms):
    """Returns the compiler a Qt platform in platforms builds with, and the features with libstdc++ runtime linking restored."""
    compiler = _PLATFORM_COMPILERS.get(platforms[0], "") if platforms else ""
    return {
        _COMPILER: compiler or settings[_COMPILER],
        _FEATURES: [f for f in settings[_FEATURES] if f != _NO_STATIC_RUNTIMES],
    }

QT_PLATFORM_TRANSITION = platforms_transition(
    implementation = lambda settings, _attr, platforms: qt_platform_settings(settings, platforms),
    inputs = [_COMPILER, _FEATURES],
    outputs = [_COMPILER, _FEATURES],
    platforms = qt_platforms,
    single = "qt",
)

QT_PLATFORMS_ATTR = {
    "platforms": attr.string_list(
        doc = "Platform label to build for. Defaults to the Qt platform of the host on a host build, else the current target platform.",
    ),
}
