"""The Qt release, modules and file layouts every cell shares."""

load("//core/pins:dx_qt.bzl", "DATA")
load(":layout_linux.bzl", LINUX_LAYOUT = "LAYOUT")
load(":layout_macos.bzl", MACOS_LAYOUT = "LAYOUT")
load(":layout_windows.bzl", WINDOWS_LAYOUT = "LAYOUT")

visibility(["//deploy/private", "//qt/tests"])

_PINS = DATA

QT_VERSION = _PINS["version"]

QT_MIRROR = _PINS["qt_mirror"]

RUNTIME_MIRROR = _PINS["runtime_mirror"]

MODULES = {
    "qtbase": struct(
        files = [],
        requires = [],
        targets = ["core", "display_cocoa", "display_wayland", "display_xcb", "fonts", "gui", "moc", "network", "platforms", "plugins_imageformats", "plugins_platformthemes", "plugins_tls", "rcc", "test", "uic", "widgets"],
    ),
    "qtdeclarative": struct(
        files = [],
        requires = ["qtbase"],
        targets = ["metatypes", "qml", "qml_imports", "qmlformat", "qmllint", "qmltyperegistrar", "qtqml_qmldir", "quick", "quick_test"],
    ),
    "qttools": struct(
        files = ["bin/lrelease", "modules/Linguist.json", "sbom/qttools-" + QT_VERSION + ".spdx.json"],
        requires = ["qtdeclarative"],
        targets = ["lrelease"],
    ),
}

LAYOUTS = {"linux": LINUX_LAYOUT, "macos": MACOS_LAYOUT, "windows": WINDOWS_LAYOUT}

WINDOWS_FONT = struct(
    sha256 = _PINS["archives"]["dejavu/dejavu-fonts-ttf-2.37.tar.bz2"]["sha256"],
    url = _PINS["archives"]["dejavu/dejavu-fonts-ttf-2.37.tar.bz2"]["urls"][0],
)
