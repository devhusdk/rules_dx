"""The Qt modules and file layouts every cell shares, kept apart from sdk.bzl so a pin edit does not re-key the Qt repositories."""

load(":layout_linux.bzl", LINUX_LAYOUT = "LAYOUT")
load(":layout_macos.bzl", MACOS_LAYOUT = "LAYOUT")
load(":layout_windows.bzl", WINDOWS_LAYOUT = "LAYOUT")

visibility(["//qt/tests"])

MODULES = {
    "qtbase": struct(
        files = [],
        requires = [],
        targets = ["core", "count_tests", "display_cocoa", "display_wayland", "display_xcb", "fonts", "gui", "moc", "network", "platforms", "plugins_imageformats", "plugins_platformthemes", "plugins_tls", "rcc", "test", "test_private_headers", "uic", "widgets"],
    ),
    "qtdeclarative": struct(
        files = [],
        requires = ["qtbase"],
        targets = ["count_quick_tests", "metatypes", "qml", "qml_imports", "qml_meta", "qmlformat", "qmllint", "qmltyperegistrar", "qtqml_qmldir", "quick", "quick_test", "quick_test_private_headers"],
    ),
    "qttools": struct(
        files = ["bin/lrelease", "modules/Linguist.json", "sbom/qttools-{version}.spdx.json"],
        requires = ["qtdeclarative"],
        targets = ["lrelease"],
    ),
}

LAYOUTS = {"linux": LINUX_LAYOUT, "macos": MACOS_LAYOUT, "windows": WINDOWS_LAYOUT}
